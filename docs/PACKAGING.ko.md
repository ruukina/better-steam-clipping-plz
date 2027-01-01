# 포터블 패키지 만들기

지원하는 운영체제별로 포터블 패키지를 만드는 방법을 설명합니다. 패키지에는 실행에 필요한 구성요소를 포함합니다.

## 필요한 것

- x86_64 Linux PC
- podman
- 인터넷 연결
- 저장 공간 약 8GB

`packaging/`의 스크립트는 bash로 작성되었고, Debian 컨테이너 안에서 실행합니다. 빌드에 필요한 도구는 `setup.sh`가 컨테이너 안에 설치합니다.

## Linux

패키지에 포함되는 것:

- 앱
- libmpv: libmpv가 없는 배포판(예: SteamOS)을 위해 포함합니다.
- 라이선스 파일

ffmpeg은 사용할 PC에 설치된 것을 전제로 합니다.

다음 명령으로 만듭니다. 결과는 `target/packaging/linux`에 `.tar.gz`로 생깁니다.

```sh
podman run --rm -v "$PWD:/src" -w /src docker.io/library/debian:12 \
    bash -c 'packaging/linux/setup.sh && packaging/linux/package.sh'
```

## Windows

패키지에 포함되는 것:

- 앱
- libmpv
- ffmpeg
- 라이선스 파일

다음 명령으로 만듭니다. 결과는 `target/packaging/windows`에 `.zip`으로 생깁니다.

```sh
podman run --rm -v "$PWD:/src" -w /src docker.io/library/debian:13 \
    bash -c 'packaging/windows/setup.sh && packaging/windows/package.sh'
```
