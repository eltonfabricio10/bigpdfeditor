#!/usr/bin/env bash
# Compila o release otimizado e monta o tarball binário completo e
# instalável do lançamento:
#
#   bigpdfeditor-<versão>-linux-<arch>.tar.gz
#   └── bigpdfeditor-<versão>-linux-<arch>/
#       ├── bin/bigpdfeditor            (stripado)
#       ├── lib/bigpdfeditor/libpdfium.so  (motor PDFium, ~8,0 MB)
#       ├── share/applications/br.bigpdfeditor.Editor.desktop
#       ├── share/icons/hicolor/…     (PNG 16–512 gerados do SVG + SVG)
#       ├── share/locale/<idioma>/LC_MESSAGES/bigpdfeditor.mo
#       ├── share/licenses/bigpdfeditor/LICENSE
#       ├── share/licenses/bigpdfeditor/THIRD-PARTY-LICENSES.md
#       ├── share/licenses/bigpdfeditor/pdfium/…  (BSD + componentes)
#       ├── share/doc/bigpdfeditor/README.md
#       └── install.sh                (DESTDIR/PREFIX, sem compilar)
#
# É esse tarball que o GitHub Release anexa (com o .sha256 ao lado)
# e que o pacote bigpdfeditor do AUR baixa e instala sem compilar.
# Destino: $DIST_DIR (padrão: dist/ na raiz do repo).
# A libpdfium.so não mora no repo: vem de $PDFIUM_DIR (padrão:
# pdfium/ na raiz) ou é baixada na hora, pinada e com sha256
# conferido, por scripts/baixar-pdfium.sh. Instalado, o conjunto
# fica em ~11 MB (binário ~3 MB + motor ~8 MB).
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

# Os PNG do ícone são gerados do SVG (fonte única) no stage, em vez
# de copiados de data/icons/…/apps/*.png. Rasterizador preferido:
# rsvg-convert (pacote librsvg2-bin); senão gdk-pixbuf-thumbnailer
# (libgdk-pixbuf2.0-bin) com o loader SVG (librsvg2-common). Sem
# nenhum dos dois, para antes de compilar, com o recado claro.
ICONE_SVG="data/icons/hicolor/scalable/apps/br.bigpdfeditor.Editor.svg"
if command -v rsvg-convert >/dev/null; then
  rasterizar_icone() { rsvg-convert -w "$1" -h "$1" "$ICONE_SVG" -o "$2"; }
elif command -v gdk-pixbuf-thumbnailer >/dev/null; then
  rasterizar_icone() { gdk-pixbuf-thumbnailer -s "$1" "$ICONE_SVG" "$2"; }
else
  echo "Falta um rasterizador de SVG para gerar os PNG do ícone:" >&2
  echo "instale librsvg2-bin (rsvg-convert) ou libgdk-pixbuf2.0-bin + librsvg2-common (gdk-pixbuf-thumbnailer com loader SVG)." >&2
  exit 1
fi

cargo build --locked --release --bin bigpdfeditor --target-dir "$TARGET_DIR"

# Motor PDFium: $PDFIUM_DIR pode apontar pra pasta do
# baixar-pdfium.sh (libpdfium.so solta) ou pra árvore extraída do
# tarball oficial (lib/libpdfium.so). Sem a lib no lugar, baixa a
# versão pinada com sha256 conferido. Nunca empacota sem o motor:
# tarball sem libpdfium.so é app que não abre PDF.
PDFIUM_DIR="${PDFIUM_DIR:-$ROOT_DIR/pdfium}"
if [[ -f "$PDFIUM_DIR/libpdfium.so" ]]; then
  PDFIUM_LIB="$PDFIUM_DIR/libpdfium.so"
elif [[ -f "$PDFIUM_DIR/lib/libpdfium.so" ]]; then
  PDFIUM_LIB="$PDFIUM_DIR/lib/libpdfium.so"
else
  bash "$ROOT_DIR/scripts/baixar-pdfium.sh" "$PDFIUM_DIR"
  PDFIUM_LIB="$PDFIUM_DIR/libpdfium.so"
fi
[[ -s "$PDFIUM_LIB" ]] || { echo "libpdfium.so não encontrada em $PDFIUM_DIR." >&2; exit 1; }
[[ -f "$PDFIUM_DIR/LICENSE" && -d "$PDFIUM_DIR/licenses" ]] || {
  echo "Faltam LICENSE/licenses do PDFium em $PDFIUM_DIR (rode scripts/baixar-pdfium.sh)." >&2
  exit 1
}

# Árvore de instalação limpa a cada rodada (nada de arquivo velho).
rm -rf "$STAGE_DIR"
mkdir -p "$STAGE_DIR/bin" \
  "$STAGE_DIR/lib/bigpdfeditor" \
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
  destino_png="$STAGE_DIR/share/icons/hicolor/${size}x${size}/apps/br.bigpdfeditor.Editor.png"
  install -d "$(dirname "$destino_png")"
  if ! rasterizar_icone "$size" "$destino_png"; then
    echo "Não consegui gerar o PNG ${size}x${size} do ícone a partir de $ICONE_SVG." >&2
    echo "Se o rasterizador é o gdk-pixbuf-thumbnailer, confira se o loader SVG (librsvg2-common) está instalado." >&2
    exit 1
  fi
  chmod 644 "$destino_png"
done
install -Dm644 "$ICONE_SVG" \
  "$STAGE_DIR/share/icons/hicolor/scalable/apps/br.bigpdfeditor.Editor.svg"

# Traduções compiladas (.po -> .mo) com o msgfmt do gettext,
# instaláveis em /usr/share/locale (12 idiomas em po/).
for po in "$ROOT_DIR"/po/*.po; do
  lang="$(basename "$po" .po)"
  install -d "$STAGE_DIR/share/locale/$lang/LC_MESSAGES"
  msgfmt --check -o "$STAGE_DIR/share/locale/$lang/LC_MESSAGES/bigpdfeditor.mo" "$po"
done

# Motor em lib/bigpdfeditor/: o app procura ../lib/bigpdfeditor/
# a partir do executável (e /usr/lib/bigpdfeditor/), então PREFIX
# qualquer (/usr, /usr/local, DESTDIR) funciona sem variável.
install -m755 "$PDFIUM_LIB" "$STAGE_DIR/lib/bigpdfeditor/libpdfium.so"

install -m644 LICENSE "$STAGE_DIR/share/licenses/bigpdfeditor/LICENSE"
install -m644 THIRD-PARTY-LICENSES.md \
  "$STAGE_DIR/share/licenses/bigpdfeditor/THIRD-PARTY-LICENSES.md"
# Avisos do PDFium e dos componentes dele (BSD/Apache/MIT…),
# do jeito que vieram no pacote oficial. Só o rust-library.html
# (2,6 MB de avisos das crates Rust dentro do PDFium) vai
# comprimido: aviso presente, sem inchar o instalado.
install -Dm644 "$PDFIUM_DIR/LICENSE" \
  "$STAGE_DIR/share/licenses/bigpdfeditor/pdfium/LICENSE"
mkdir -p "$STAGE_DIR/share/licenses/bigpdfeditor/pdfium/licenses"
for aviso in "$PDFIUM_DIR"/licenses/*; do
  nome="$(basename "$aviso")"
  if [[ "$nome" == "rust-library.html" ]]; then
    gzip -n -c "$aviso" > "$STAGE_DIR/share/licenses/bigpdfeditor/pdfium/licenses/rust-library.html.gz"
    chmod 644 "$STAGE_DIR/share/licenses/bigpdfeditor/pdfium/licenses/rust-library.html.gz"
  else
    install -Dm644 "$aviso" \
      "$STAGE_DIR/share/licenses/bigpdfeditor/pdfium/licenses/$nome"
  fi
done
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
