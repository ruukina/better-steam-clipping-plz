# Building the portable packages

This guide explains how to build the portable package for each supported operating system. The packages include the components needed to run the app.

## What you need

- An x86_64 Linux PC
- podman
- An internet connection
- About 8 GB of disk space

The scripts in `packaging/` are written in bash and run inside a Debian container. `setup.sh` installs the tools needed for the build inside the container.

## Linux

The package includes:

- The app
- libmpv: included for distributions that do not have it, such as SteamOS.
- License files

ffmpeg is expected to be installed on the PC where the app is used.

Build the package with the following command. The result is a `.tar.gz` file in `target/packaging/linux`.

```sh
podman run --rm -v "$PWD:/src" -w /src docker.io/library/debian:12 \
    bash -c 'packaging/linux/setup.sh && packaging/linux/package.sh'
```

## Windows

The package includes:

- The app
- libmpv
- ffmpeg
- License files

Build the package with the following command. The result is a `.zip` file in `target/packaging/windows`.

```sh
podman run --rm -v "$PWD:/src" -w /src docker.io/library/debian:13 \
    bash -c 'packaging/windows/setup.sh && packaging/windows/package.sh'
```
