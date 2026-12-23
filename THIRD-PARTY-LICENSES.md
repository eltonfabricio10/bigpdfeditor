# Licenças de terceiros

## Tabler Icons

Os ícones em `assets/icons/` são do projeto **Tabler Icons**, de **Paweł Kuna**,
baixados do repositório oficial `tabler/tabler-icons` no GitHub
(pasta `icons/outline/`, estilo outline), e usados sob a licença MIT abaixo.
Os arquivos são embutidos localmente no app; nenhum ícone é baixado em tempo
de execução. A única alteração feita nos SVGs foi remover o comentário de
metadados (tags/categoria/unicode) do início de cada arquivo, para mantê-los
pequenos; o desenho não foi alterado e a cor segue o tema via
`stroke="currentColor"`.

Ícones usados (25):

- `folder-open.svg` — abrir
- `file-upload.svg` — abrir arquivo
- `copy-plus.svg` — salvar cópia
- `arrow-back-up.svg` — desfazer
- `arrow-forward-up.svg` — refazer
- `forms.svg` — modo Preencher
- `pencil.svg` — modo Editar
- `calendar.svg` — data de hoje
- `signature.svg` — assinatura
- `x.svg` — X nas caixinhas
- `bold.svg` — negrito
- `italic.svg` — itálico
- `underline.svg` — sublinhado
- `align-left.svg` — alinhar à esquerda
- `align-center.svg` — centralizar
- `align-right.svg` — alinhar à direita
- `align-left-justified.svg` — justificar
- `photo.svg` — imagem
- `settings.svg` — configurações
- `zoom-in.svg` — aumentar zoom
- `zoom-out.svg` — diminuir zoom
- `chevron-left.svg` — página anterior
- `chevron-right.svg` — próxima página
- `typography.svg` — fonte/tamanho
- `palette.svg` — cor

### Licença MIT do Tabler Icons

```
MIT License

Copyright (c) 2020-2026 Paweł Kuna

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## PDFium (motor de PDF)

O reconhecimento, a renderização e a edição no lugar usam o
**PDFium**, biblioteca livre do projeto Chromium, carregada em
tempo de execução (`libpdfium.so`, ~8,0 MB). Como não há pacote
do PDFium nos repositórios oficiais do Arch, o tarball do
lançamento embute a biblioteca em `lib/bigpdfeditor/libpdfium.so`
(instalado, o conjunto fica em ~11 MB); ela **não** é commitada
neste repositório. Quem compila do fonte baixa a mesma cópia com
`scripts/baixar-pdfium.sh` (versão pinada, sha256 conferido) ou
aponta `BIGPDFEDITOR_PDFIUM` pra uma libpdfium do sistema.

- Versão pinada: **PDFium 161.0.8218.0** (build `chromium/8218`),
  binário pré-compilado do projeto **bblanchon/pdfium-binaries**
  (`pdfium-linux-x64.tgz`, sem V8):
  <https://github.com/bblanchon/pdfium-binaries/releases/download/chromium/8218/pdfium-linux-x64.tgz>
- sha256 do tarball:
  `56a043d7a70a28d990a6dad6a72c84f7587d41c5ed763c830da58e06e3fcbc3b`
- sha256 da `libpdfium.so` (8.365.128 bytes):
  `b65f72ac27330bd778f737aa7f2db92d1749c67cda8e19a179d1328464e98aaa`
- Licença do PDFium: **BSD-3-Clause** (texto abaixo; o arquivo
  `licenses/pdfium.txt` do pacote oficial traz também a
  Apache-2.0 de partes do código).
- Licença do empacotamento bblanchon: MIT (arquivo `LICENSE` do
  pacote, instalado junto em
  `share/licenses/bigpdfeditor/pdfium/LICENSE`).

### Componentes dentro do PDFium

O binário do PDFium embute componentes de terceiros (Abseil,
AGG, Brotli, Dragonbox, fast_float, FreeType, HarfBuzz, Highway,
ICU, Little CMS, libjpeg-turbo, OpenJPEG, libyuv, LLVM libc,
simdutf, zlib e crates Rust, entre outros). Os avisos completos
de cada um, do jeito que vêm no pacote oficial, são instalados
junto com o app em
`share/licenses/bigpdfeditor/pdfium/licenses/`:

`abseil.txt`, `agg23.txt`, `brotli.txt`,
`dragonbox-Apache2-LLVM.txt`, `dragonbox-Boost.txt`,
`fast_float.txt`, `freetype.txt`, `harfbuzz.txt`, `highway.txt`,
`icu.txt`, `lcms.txt`, `libjpeg_turbo.ijg`, `libjpeg_turbo.md`,
`libopenjpeg.txt`, `libyuv.txt`, `llvm-libc.txt`, `pdfium.txt`,
`simdutf.txt`, `zlib.txt` e `rust-library.html.gz` (avisos das
crates Rust, comprimido porque o HTML tem 2,6 MB).

### Licença BSD-3-Clause do PDFium

```
Copyright 2014 The PDFium Authors

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are
met:

   * Redistributions of source code must retain the above copyright
notice, this list of conditions and the following disclaimer.
   * Redistributions in binary form must reproduce the above
copyright notice, this list of conditions and the following disclaimer
in the documentation and/or other materials provided with the
distribution.
   * Neither the name of Google Inc. nor the names of its
contributors may be used to endorse or promote products derived from
this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
"AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT
OWNER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT
LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY
THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
(INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```
