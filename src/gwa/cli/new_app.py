import json
import re
import shutil
import subprocess
from collections.abc import MutableMapping
from pathlib import Path
from stat import S_IMODE
from tempfile import NamedTemporaryFile
from typing import Annotated
from urllib.parse import urlsplit

import tomlkit
import typer
from filelock import FileLock, Timeout
from tomlkit.exceptions import TOMLKitError

from gwa.cli import console

APP_NAME = re.compile(r"[a-z][a-z0-9]*(?:-[a-z0-9]+)*")
HOST_LABEL = re.compile(r"[a-z0-9](?:[a-z0-9-]*[a-z0-9])?")
DOMAIN = re.compile(r"(?:[a-z0-9](?:[a-z0-9-]*[a-z0-9])?\.)+[a-z]{2,}")
GENERATED = {"node_modules", ".svelte-kit", ".vite", "dist", "build"}


def find_workspace(start: Path) -> Path:
    start = start.resolve()
    for directory in (start, *start.parents):
        for workspace in (directory / "src", directory):
            if (
                (workspace / "deno.json").is_file()
                and (workspace / "apps/svelte/deno.json").is_file()
                and (workspace / "deploy.toml").is_file()
            ):
                return workspace
    raise ValueError(
        f"No GWA app workspace found from {start}. Pass --project-dir pointing to the web client."
    )


def deployment(
    path: Path, name: str, host: str | None, local: bool
) -> tuple[str | None, str | None]:
    document = tomlkit.parse(path.read_text(encoding="utf-8"))
    domain = document.get("domain")
    if not isinstance(domain, str) or not DOMAIN.fullmatch(domain):
        raise ValueError("deploy.toml domain must be a domain name.")

    api = document.get("api")
    api_host = api.get("host") if isinstance(api, MutableMapping) else None
    api_dev = api.get("dev") if isinstance(api, MutableMapping) else None
    if not isinstance(api_host, str) or not HOST_LABEL.fullmatch(api_host):
        raise ValueError("deploy.toml api.host must be a subdomain label.")
    if not isinstance(api_dev, str) or not urlsplit(api_dev).scheme:
        raise ValueError("deploy.toml api.dev must be a full URL.")

    apps = document.get("apps")
    if not isinstance(apps, MutableMapping):
        raise TypeError("deploy.toml requires an [apps] table.")
    for app, app_host in apps.items():
        if not isinstance(app_host, str) or not HOST_LABEL.fullmatch(app_host):
            raise ValueError(f"deploy.toml apps.{app} must be a subdomain label.")

    if local:
        return None, None
    host = host if host is not None else f"{api_host.removesuffix('-api')}-{name}"
    if not HOST_LABEL.fullmatch(host):
        raise ValueError(f"{host!r} must be a subdomain label.")
    if name in apps:
        raise ValueError(f"deploy.toml [apps] already lists {name}.")
    origin = f"https://{host}.{domain}"
    if host == api_host or host in apps.values():
        raise ValueError(f"{origin} is already taken in deploy.toml.")
    apps[name] = host
    return document.as_string(), origin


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
    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    if not isinstance(manifest, dict):
        raise TypeError("The Svelte app manifest must be a JSON object.")
    manifest.update(
        name=f"@apps/{name}",
        version="0.0.1",
        description=description
        if description is not None
        else f"{name.capitalize()} app for GWA Client",
    )
    manifest_path.write_text(
        json.dumps(manifest, indent="\t", ensure_ascii=False) + "\n", encoding="utf-8"
    )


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
    workspace: Path, name: str, description: str | None, host: str | None, local: bool
) -> None:
    apps = workspace / "apps"
    target = apps / name
    deploy_file = workspace / "deploy.toml"
    with FileLock(str(workspace / ".gwa-new-app.lock"), timeout=0):
        if target.exists() or target.is_symlink():
            raise ValueError(f"{target} already exists.")
        deploy_text, origin = deployment(deploy_file, name, host, local)
        target.mkdir()
        try:
            shutil.copytree(
                apps / "svelte",
                target,
                ignore=ignore_template_files,
                dirs_exist_ok=True,
            )
            customize_app(target, name, description)
            # SvelteKit uses this compiler for sync, as in the web client's prepare recipe.
            subprocess.run(
                ["deno", "install", "--quiet", "--entrypoint", "npm:typescript@6"],
                cwd=workspace,
                check=True,
            )
            subprocess.run(
                ["deno", "run", "-A", "npm:@sveltejs/kit/svelte-kit", "sync"],
                cwd=target,
                check=True,
            )
            if deploy_text is not None:
                write_deployment(deploy_file, deploy_text)
        except BaseException:
            shutil.rmtree(target)
            raise

    console.print(f"Created @apps/{name} in {target}", markup=False)
    if origin is not None:
        console.print(f"Deployment origin: {origin}", markup=False)


def new_app(
    name: Annotated[str, typer.Argument(help="Name of the new web app.")],
    description: Annotated[
        str | None, typer.Option(help="Description in the app manifest.")
    ] = None,
    host: Annotated[
        str | None, typer.Option(help="Deployment subdomain label.")
    ] = None,
    local: Annotated[
        bool, typer.Option("--local", help="Keep the app out of deploy.toml.")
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
    if local and host is not None:
        raise typer.BadParameter("--local and --host are mutually exclusive.")

    try:
        scaffold(
            find_workspace(project_dir or Path.cwd()),
            normalized,
            description,
            host,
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
