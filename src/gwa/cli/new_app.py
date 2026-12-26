import json
import re
import shutil
import subprocess
from pathlib import Path
from stat import S_IMODE
from tempfile import NamedTemporaryFile
from typing import Annotated

import tomlkit
import typer
from filelock import FileLock, Timeout
from tomlkit.exceptions import TOMLKitError

from gwa.cli import console

APP_NAME = re.compile(r"[a-z][a-z0-9]*(?:-[a-z0-9]+)*")
GENERATED = {"node_modules", ".svelte-kit", ".vite", "dist", "build"}


def find_workspace(start: Path) -> Path:
    start = start.resolve()
    for directory in (start, *start.parents):
        source = directory / "src" if (directory / "src/deploy.toml").is_file() else directory
        workspace = source / "client/web/src"
        if (
            (source / "deploy.toml").is_file()
            and (workspace / "deno.json").is_file()
            and (workspace / "apps/svelte/deno.json").is_file()
        ):
            return workspace
    raise ValueError(f"No GWA project with src/deploy.toml found from {start}.")


def plan_port(source: Path, name: str, port: int | None) -> int:
    """Let the project's shared resolver validate the candidate and choose its port."""
    args = ["deno", "run", "--no-config", "--allow-read", "config/resolve.ts", "new-app", name]
    if port is not None:
        args.append(str(port))
    result = subprocess.run(args, cwd=source, check=True, text=True, stdout=subprocess.PIPE)
    return int(result.stdout)


def ignore_template_files(directory: str, names: list[str]) -> set[str]:
    return {
        name
        for name in names
        if name in GENERATED or (Path(directory) / name).is_symlink()
    }


def customize_app(target: Path, name: str, description: str | None) -> None:
    logo = target / "src/lib/assets/svelte.svg"
    if logo.is_file():
        logo.rename(logo.with_name(f"{name}.svg"))

    for path in target.rglob("*"):
        if path.is_file() and path.suffix in {".ts", ".svelte", ".html", ".css"}:
            content = path.read_text(encoding="utf-8")
            updated = re.sub(r'(["/])svelte\.svg', rf"\g<1>{name}.svg", content)
            updated = re.sub(r"@apps/svelte\b", f"@apps/{name}", updated)
            if updated != content:
                path.write_text(updated, encoding="utf-8")

    manifest_path = target / "deno.json"
    content = manifest_path.read_text(encoding="utf-8")
    fields = {
        "name": f"@apps/{name}",
        "version": "0.0.1",
        "description": description
        if description is not None
        else f"{name.capitalize()} app for GWA Client",
    }
    # Edit the three values in place: the rest of the file keeps its formatting.
    for key, value in fields.items():
        encoded = json.dumps(value, ensure_ascii=False)
        content, found = re.subn(
            rf'("{key}"\s*:\s*)"(?:[^"\\]|\\.)*"',
            lambda match: match[1] + encoded,
            content,
            count=1,
        )
        if not found:
            raise ValueError(f"The Svelte app manifest has no {key}.")
    manifest_path.write_text(content, encoding="utf-8")


def write_deployment(path: Path, text: str) -> None:
    with NamedTemporaryFile(
        dir=path.parent, mode="w", encoding="utf-8", delete=False
    ) as file:
        temporary = Path(file.name)
        try:
            file.write(text)
            file.close()
            temporary.chmod(S_IMODE(path.stat().st_mode))
            temporary.replace(path)
        finally:
            temporary.unlink(missing_ok=True)


def scaffold(
    workspace: Path, name: str, description: str | None, port: int | None, local: bool
) -> None:
    apps = workspace / "apps"
    target = (workspace / "drafts" if local else apps) / name
    source = workspace.parents[2]
    deploy_file = source / "client/deploy.toml"
    with FileLock(str(workspace / ".gwa-new-app.lock"), timeout=0):
        if target.exists() or target.is_symlink():
            raise ValueError(f"{target} already exists.")
        if not local:
            port = plan_port(source, name, port)
            original = deploy_file.read_text(encoding="utf-8")
            document = tomlkit.parse(original)
            document["apps"][name] = port
            deploy_text = document.as_string()
        target.mkdir(parents=True)
        try:
            shutil.copytree(
                apps / "svelte",
                target,
                ignore=ignore_template_files,
                dirs_exist_ok=True,
            )
            customize_app(target, name, description)
            if not local:
                write_deployment(deploy_file, deploy_text)
            # SvelteKit uses this compiler for sync, as in the web client's prepare recipe.
            subprocess.run(
                [
                    "deno",
                    "install",
                    "--quiet",
                    "--config",
                    str(workspace / "deno.json"),
                    "--entrypoint",
                    "npm:typescript@6",
                ],
                cwd=workspace,
                check=True,
            )
            subprocess.run(
                [
                    "deno",
                    "run",
                    "-A",
                    "--config",
                    str(workspace / "deno.json"),
                    "npm:@inlang/paraglide-js",
                    "compile",
                    "--project",
                    str(workspace / "translations/project.inlang"),
                ],
                cwd=workspace,
                check=True,
            )
            subprocess.run(
                [
                    "deno",
                    "run",
                    "-A",
                    "--config",
                    str(workspace / "deno.json"),
                    "npm:@sveltejs/kit/svelte-kit",
                    "sync",
                ],
                cwd=target,
                check=True,
            )
        except BaseException:
            if not local and deploy_file.read_text(encoding="utf-8") == deploy_text:
                write_deployment(deploy_file, original)
            shutil.rmtree(target)
            raise

    if local:
        console.print(f"Created unregistered draft in {target}", markup=False)
        return
    console.print(f"Created @apps/{name} in {target}", markup=False)
    console.print(f"http://localhost:{port}/{name}/", markup=False)


def new_app(
    name: Annotated[str, typer.Argument(help="Name of the new web app.")],
    description: Annotated[
        str | None, typer.Option(help="Description in the app manifest.")
    ] = None,
    port: Annotated[
        int | None, typer.Option(help="Dev port (defaults to next free port).")
    ] = None,
    local: Annotated[
        bool, typer.Option("--local", help="Create an unregistered draft outside the app workspace.")
    ] = False,
    project_dir: Annotated[
        Path | None, typer.Option(help="Path to the GWA web client.")
    ] = None,
) -> None:
    """Scaffold a new Svelte app in an existing GWA web client."""
    normalized = re.sub(r"[\s_]+", "-", name.strip().lower().removeprefix("@apps/"))
    if not APP_NAME.fullmatch(normalized):
        raise typer.BadParameter(
            "Use lowercase letters, digits, and single hyphens, starting with a letter.",
            param_hint="name",
        )
    if local and port is not None:
        raise typer.BadParameter("--local and --port are mutually exclusive.")

    try:
        scaffold(
            find_workspace(project_dir or Path.cwd()),
            normalized,
            description,
            port,
            local,
        )
    except Timeout:
        console.print("Another app is being created in this workspace.", style="red")
        raise typer.Exit(1) from None
    except subprocess.CalledProcessError as error:
        raise typer.Exit(
            error.returncode if error.returncode > 0 else 128 - error.returncode
        ) from None
    except KeyboardInterrupt:
        raise typer.Exit(130) from None
    except (OSError, TypeError, ValueError, TOMLKitError) as error:
        console.print(str(error), style="red", markup=False, highlight=False)
        raise typer.Exit(1) from None
