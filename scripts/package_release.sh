#!/usr/bin/env bash
# Compila o release otimizado e monta o tarball binário completo e
# instalável do lançamento:
#
#   bigpdfeditor-<versão>-linux-<arch>.tar.gz
#   └── bigpdfeditor-<versão>-linux-<arch>/
#       ├── bin/bigpdfeditor            (stripado)
#       ├── share/applications/br.bigpdfeditor.Editor.desktop
#       ├── share/icons/hicolor/…     (PNG 16–512 + SVG)
#       ├── share/locale/<idioma>/LC_MESSAGES/bigpdfeditor.mo
#       ├── share/licenses/bigpdfeditor/LICENSE
#       ├── share/doc/bigpdfeditor/README.md
#       └── install.sh                (DESTDIR/PREFIX, sem compilar)
#
# É esse tarball que o GitHub Release anexa (com o .sha256 ao lado)
# e que o pacote bigpdfeditor do AUR baixa e instala sem compilar.
# Destino: $DIST_DIR (padrão: dist/ na raiz do repo).
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DIST_DIR="${DIST_DIR:-$ROOT_DIR/dist}"
# Resolve relative destinations against the caller's working directory, not ROOT_DIR.
mkdir -p "$DIST_DIR"
DIST_DIR="$(cd "$DIST_DIR" && pwd)"
TARGET_DIR="$ROOT_DIR/target"
ARCH="$(uname -m)"
VERSION="$(sed -n 's/^version = "\([0-9][^"]*\)"/\1/p' "$ROOT_DIR/Cargo.toml" | head -1)"
if [[ -z "$VERSION" ]]; then
  echo "Não achei a versão no Cargo.toml." >&2
  exit 1
fi
BUNDLE="bigpdfeditor-$VERSION-linux-$ARCH"
STAGE_DIR="$DIST_DIR/$BUNDLE"
ARCHIVE_PATH="$DIST_DIR/$BUNDLE.tar.gz"

cd "$ROOT_DIR"

cargo build --locked --release --bin bigpdfeditor --target-dir "$TARGET_DIR"

# Árvore de instalação limpa a cada rodada (nada de arquivo velho).
rm -rf "$STAGE_DIR"
mkdir -p "$STAGE_DIR/bin" \
  "$STAGE_DIR/share/applications" \
  "$STAGE_DIR/share/licenses/bigpdfeditor" \
  "$STAGE_DIR/share/doc/bigpdfeditor"

install -m755 "$TARGET_DIR/release/bigpdfeditor" "$STAGE_DIR/bin/bigpdfeditor"
# O profile release já stripa (strip = true no Cargo.toml); o strip
# explícito garante o binário enxuto mesmo se o profile mudar.
if [[ "$(head -c 4 "$STAGE_DIR/bin/bigpdfeditor")" == $'\x7fELF' ]] \
   && command -v strip >/dev/null; then
  strip --strip-unneeded "$STAGE_DIR/bin/bigpdfeditor"
fi

install -m644 data/applications/br.bigpdfeditor.Editor.desktop \
  "$STAGE_DIR/share/applications/br.bigpdfeditor.Editor.desktop"
for size in 16 24 32 48 64 128 256 512; do
  install -Dm644 "data/icons/hicolor/${size}x${size}/apps/br.bigpdfeditor.Editor.png" \
    "$STAGE_DIR/share/icons/hicolor/${size}x${size}/apps/br.bigpdfeditor.Editor.png"
done
install -Dm644 data/icons/hicolor/scalable/apps/br.bigpdfeditor.Editor.svg \
  "$STAGE_DIR/share/icons/hicolor/scalable/apps/br.bigpdfeditor.Editor.svg"

# Traduções compiladas (.po -> .mo) com o msgfmt do gettext,
# instaláveis em /usr/share/locale (12 idiomas em po/).
for po in "$ROOT_DIR"/po/*.po; do
  lang="$(basename "$po" .po)"
  install -d "$STAGE_DIR/share/locale/$lang/LC_MESSAGES"
  msgfmt --check -o "$STAGE_DIR/share/locale/$lang/LC_MESSAGES/bigpdfeditor.mo" "$po"
done

install -m644 LICENSE "$STAGE_DIR/share/licenses/bigpdfeditor/LICENSE"
install -m644 README.md "$STAGE_DIR/share/doc/bigpdfeditor/README.md"
install -m755 scripts/install-binary.sh "$STAGE_DIR/install.sh"

# Tar ordenado e sem dono/grupo da máquina que compilou.
tar --sort=name --owner=0 --group=0 --numeric-owner \
  -cf - -C "$DIST_DIR" "$BUNDLE" | gzip -n > "$ARCHIVE_PATH"
# sha256 publicado ao lado do tarball no GitHub Release (conferível
# com `sha256sum -c`) e gravado no PKGBUILD do bigpdfeditor.
(cd "$DIST_DIR" && sha256sum "$BUNDLE.tar.gz" > "$BUNDLE.tar.gz.sha256")

echo "Release bundle created at $ARCHIVE_PATH"
cat "$ARCHIVE_PATH.sha256"
