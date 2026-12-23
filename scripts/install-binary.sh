#!/usr/bin/env bash
# Instala o tarball binário do BigPDFEditor sem compilar nada.
# Vai dentro do tarball do lançamento, ao lado de bin/, lib/ e
# share/. O motor PDFium (lib/bigpdfeditor/libpdfium.so, ~8 MB)
# vai junto: instalado em $PREFIX/lib/bigpdfeditor/, é onde o
# app procura (../lib/bigpdfeditor/ a partir do executável).
#
# Uso: ./install.sh            (instala em /usr; use sudo se precisar)
#      PREFIX=/usr/local ./install.sh
#      DESTDIR=/tmp/stage ./install.sh   (simulação/empacotamento)
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
dest="${DESTDIR:-}${PREFIX:-/usr}"

install -Dm755 "$here/bin/bigpdfeditor" "$dest/bin/bigpdfeditor"
install -Dm755 "$here/lib/bigpdfeditor/libpdfium.so" \
  "$dest/lib/bigpdfeditor/libpdfium.so"
install -Dm644 "$here/share/applications/br.bigpdfeditor.Editor.desktop" \
  "$dest/share/applications/br.bigpdfeditor.Editor.desktop"
for icon in "$here"/share/icons/hicolor/*/apps/br.bigpdfeditor.Editor.*; do
  size="$(basename "$(dirname "$(dirname "$icon")")")"
  install -Dm644 "$icon" \
    "$dest/share/icons/hicolor/$size/apps/$(basename "$icon")"
done
for mo in "$here"/share/locale/*/LC_MESSAGES/bigpdfeditor.mo; do
  lang="$(basename "$(dirname "$(dirname "$mo")")")"
  install -Dm644 "$mo" "$dest/share/locale/$lang/LC_MESSAGES/bigpdfeditor.mo"
done
install -Dm644 "$here/share/licenses/bigpdfeditor/LICENSE" \
  "$dest/share/licenses/bigpdfeditor/LICENSE"
install -Dm644 "$here/share/licenses/bigpdfeditor/THIRD-PARTY-LICENSES.md" \
  "$dest/share/licenses/bigpdfeditor/THIRD-PARTY-LICENSES.md"
install -Dm644 "$here/share/licenses/bigpdfeditor/pdfium/LICENSE" \
  "$dest/share/licenses/bigpdfeditor/pdfium/LICENSE"
for aviso in "$here"/share/licenses/bigpdfeditor/pdfium/licenses/*; do
  install -Dm644 "$aviso" \
    "$dest/share/licenses/bigpdfeditor/pdfium/licenses/$(basename "$aviso")"
done
install -Dm644 "$here/share/doc/bigpdfeditor/README.md" \
  "$dest/share/doc/bigpdfeditor/README.md"

echo "BigPDFEditor instalado em $dest/bin/bigpdfeditor"
