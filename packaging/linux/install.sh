#!/bin/sh
# Instala o Diver Down a partir de um binário local ou do release Linux.
set -eu

REPO="SoulBreathe/Diver-Down"
VERSION="${DIVER_DOWN_VERSION:-0.1.23}"
PREFIX="${HOME}/.local"
SYSTEM=0
UNINSTALL=0
SOURCE=""

usage() {
    cat <<EOF
Uso: $0 [opções] [binário]

Opções:
  --system       instala em /usr/local/bin e /usr/local/share
  --uninstall   remove a instalação do Diver Down
  --version V   baixa o release V (padrão: ${VERSION})
  --help        mostra esta ajuda

Sem um binário local, baixa o tarball Linux do GitHub.
EOF
}

while [ "$#" -gt 0 ]; do
    case "$1" in
        --system) SYSTEM=1 ;;
        --uninstall) UNINSTALL=1 ;;
        --version)
            shift
            [ "$#" -gt 0 ] || { echo "--version precisa de um valor" >&2; exit 2; }
            VERSION="$1"
            ;;
        --help|-h) usage; exit 0 ;;
        --*) echo "opção desconhecida: $1" >&2; usage >&2; exit 2 ;;
        *) SOURCE="$1" ;;
    esac
    shift
done

if [ "$SYSTEM" -eq 1 ]; then
    PREFIX="/usr/local"
    DATA_DIR="/usr/local/share"
else
    DATA_DIR="${XDG_DATA_HOME:-${HOME}/.local/share}"
fi
BIN_DIR="${PREFIX}/bin"
APP_DIR="${DATA_DIR}/applications"
ICON_DIR="${DATA_DIR}/icons/hicolor/256x256/apps"
BIN_PATH="${BIN_DIR}/diver-down"
DESKTOP_PATH="${APP_DIR}/diver-down.desktop"
ICON_PATH="${ICON_DIR}/diver-down.png"

if [ "$UNINSTALL" -eq 1 ]; then
    rm -f "$BIN_PATH" "$DESKTOP_PATH" "$ICON_PATH"
    rmdir "$ICON_DIR" 2>/dev/null || true
    rmdir "${DATA_DIR}/icons/hicolor/256x256" 2>/dev/null || true
    rmdir "${DATA_DIR}/icons/hicolor" 2>/dev/null || true
    rmdir "${DATA_DIR}/icons" 2>/dev/null || true
    rmdir "$APP_DIR" 2>/dev/null || true
    echo "Diver Down removido de ${PREFIX}."
    exit 0
fi

TMP_DIR="$(mktemp -d)"
cleanup() { rm -rf "$TMP_DIR"; }
trap cleanup EXIT INT TERM

SCRIPT_DIR="$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)"

fetch_file() {
    URL="$1"
    DEST="$2"
    if command -v curl >/dev/null 2>&1; then
        curl --fail --location --retry 3 --output "$DEST" "$URL"
    elif command -v wget >/dev/null 2>&1; then
        wget --output-document="$DEST" "$URL"
    else
        echo "curl ou wget é necessário para obter os arquivos da instalação" >&2
        exit 1
    fi
}

asset_file() {
    NAME="$1"
    LOCAL="$SCRIPT_DIR/$NAME"
    if [ -f "$LOCAL" ]; then
        printf '%s\n' "$LOCAL"
    else
        DEST="$TMP_DIR/$NAME"
        fetch_file "https://raw.githubusercontent.com/${REPO}/v${VERSION}/packaging/linux/${NAME}" "$DEST"
        printf '%s\n' "$DEST"
    fi
}

if [ -n "$SOURCE" ]; then
    case "$SOURCE" in
        /*|./*|../*) SOURCE_PATH="$SOURCE" ;;
        *) SOURCE_PATH="$(pwd)/$SOURCE" ;;
    esac
    [ -f "$SOURCE_PATH" ] || { echo "arquivo não encontrado: $SOURCE_PATH" >&2; exit 1; }
    if [ "$(basename "$SOURCE_PATH")" = "diver-down" ]; then
        BIN_SOURCE="$SOURCE_PATH"
    else
        tar -xzf "$SOURCE_PATH" -C "$TMP_DIR"
        BIN_SOURCE="$TMP_DIR/diver-down"
    fi
else
    ARCHIVE="$TMP_DIR/diver-down-linux-amd64.tar.gz"
    URL="https://github.com/${REPO}/releases/download/v${VERSION}/diver-down-linux-amd64.tar.gz"
    command -v curl >/dev/null 2>&1 || command -v wget >/dev/null 2>&1 || {
        echo "curl ou wget é necessário para baixar o release" >&2
        exit 1
    }
    fetch_file "$URL" "$ARCHIVE"
    tar -xzf "$ARCHIVE" -C "$TMP_DIR"
    BIN_SOURCE="$TMP_DIR/diver-down"
fi

[ -f "$BIN_SOURCE" ] || { echo "o pacote não contém o binário diver-down" >&2; exit 1; }
DESKTOP_SOURCE="$(asset_file diver-down.desktop)"
ICON_SOURCE="$(asset_file diver-down.png)"
mkdir -p "$BIN_DIR" "$APP_DIR" "$ICON_DIR"
install -Dm755 "$BIN_SOURCE" "$BIN_PATH"
install -Dm644 "$ICON_SOURCE" "$ICON_PATH"
sed "s|^Exec=.*|Exec=${BIN_PATH}|; s|^Icon=.*|Icon=${ICON_PATH}|" \
    "$DESKTOP_SOURCE" > "$DESKTOP_PATH"
chmod 644 "$DESKTOP_PATH"

echo "Diver Down instalado em ${BIN_PATH}"
echo "Execute: ${BIN_PATH}"
