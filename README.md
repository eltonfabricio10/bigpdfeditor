<p align="center">
  <img src="data/icons/hicolor/scalable/apps/br.bigpdfeditor.Editor.svg" width="128" alt="Ícone do BigPDFEditor">
</p>

<h1 align="center">BigPDFEditor</h1>

<p align="center">
  Editor de PDF enxuto em Rust + GTK4/Libadwaita, feito pra preencher
  e editar documento sem suíte carregada, sem assinatura paga,
  sem limite diário e sem marca d'água.
</p>

<p align="center">
  <em>English summary at the <a href="#english-summary">end of this file</a>.</em>
</p>

Irmão do **BigPDFView** (leitor leve focado em imprimir), o
BigPDFEditor é a mesa de trabalho: **uma mesa só**, sem trocar de
modo. O clique decide pelo que está embaixo dele.

> **Estado: alpha, em testes reais.** O app já faz o trabalho
> principal e tem suíte de testes, mas ainda está sendo ajustado
> com PDFs reais do uso diário. Use a cópia salva, confira o
> resultado — o original nunca é tocado.

## O que ele faz

- **Clicou na linha ou na caixinha — preenche.** Digita alinhado
  na linha, Tab pula pra próxima, X nas caixinhas, data de hoje
  num clique, assinatura guardada como imagem num clique (fundo
  branco vira transparente) e dados guardados (nome, endereço,
  telefone…) sugeridos pelo rótulo do campo — sugestão visível,
  nunca preenchida escondido. Tudo guardado só no seu computador.
- **Clicou no parágrafo — reescreve.** O parágrafo vira um bloco
  único que quebra na margem e empurra o resto pra baixo (ou puxa
  pra cima ao encolher); o que estoura continua em página nova e
  palavra gigante quebra sem vazar. Enter só quebra a linha, sem
  respiro extra. Clicar pra editar não muda tamanho, tipo nem cor
  da letra — só muda se você mudar no painel.
- **Clicou na imagem — mexe.** Mover, redimensionar, apagar e
  substituir a imagem que já está no PDF, e inserir imagem nova.
- **Clicou em área em branco — não acontece nada.** Editor só
  abre onde já tem campo, texto ou imagem.
- **Preencher e reescrever não se misturam:** campo de
  preenchimento tem fundo azul; parágrafo editável tem contorno
  laranja tracejado, sem fundo. Clicou num, abre aquele — nunca
  o outro por cima.
- **Menu simples** na barra de cima, com nome em cada recurso:
  abrir, salvar cópia, fechar documento, apagar imagem,
  configurações e sobre.
- **Rolagem contínua:** as páginas ficam empilhadas e rolar
  atravessa de uma pra outra, sem botão de trocar página.
- **Painel lateral de edição**, à direita da folha, com nome em
  cada opção: campo selecionado mostra o de preencher (Fonte,
  Tamanho, Cor, negrito/itálico/sublinhado, alinhamento,
  aplicar em todos, dados guardados nomeados e limpar campo);
  parágrafo mostra o de reescrever (também espaçamento entre
  linhas, recuo da primeira linha e o nome real da fonte
  original); imagem mostra girar, tamanho exato em cm, cortar,
  brilho/contraste/saturação, preto e branco, transparência,
  sombra, propriedades, substituir e apagar; sem seleção, o
  documento (inserir imagem, girar página, inserir página em
  branco, apagar página e as margens do layout em cm).
  **Alinhar na folha** (centro, margens, topo e base) vale pra
  imagem e parágrafo, com guias de encaixe ao arrastar. Sem
  documento, painel nenhum na tela vazia. A lateral pode ser
  ocultada (botão na barra de cima, menu ou **F9**) e ficar à
  esquerda ou à direita (Configurações).
  **Data de hoje** e **Assinatura** ficam na barra de cima, com
  nome visível, ao lado do zoom (lupa−, percentual, lupa+).
  Lupa é só zoom: tamanho de fonte é o controle **Tamanho**,
  com −/+ nomeados na lateral.
- **Fonte do documento na tela:** ao editar um parágrafo, a
  prioridade é do PDF — fonte embutida aproveitável (e com
  licença que permite) é usada na edição; senão, a família
  exata instalada no sistema; caractere sem glifo cai pra
  equivalente só nele. Sem banco de fontes no app: quem guarda
  as fontes do sistema é o fontconfig.
- **Barra de rolagem vertical visível**, mostrando onde você
  está no documento inteiro; arrastar rola até lá.
- **Janela do seu jeito:** tamanho, maximizada, largura, lado
  e visibilidade do painel lateral (divisória arrastável)
  ficam guardados nas configurações do programa e voltam na
  próxima abertura.
- **Diálogo de arquivo novo** (GtkFileDialog): abrir, salvar
  cópia e escolher imagem usam o diálogo atual do GTK — pelo
  portal quando ele existe, pelo diálogo do próprio GTK
  quando não.
- **Desfazer/refazer** e **salvar cópia achatada**, pronta pra
  imprimir ou mandar.

No clique ambíguo (campo colado em texto), o campo ganha
prioridade — preencher é o uso pesado.

## Respeito ao documento

- **Nunca sobrescreve o original.** Salvar é sempre uma cópia.
- **A permissão do PDF manda, por ação:** se o documento só
  permite preencher, clicar num parágrafo avisa curto e não edita
  — e vice-versa.
- **PDF com senha** pede a senha ao abrir; a cópia salva sai
  recifrada com a mesma senha e permissões por padrão. Tirar a
  senha só por escolha explícita, e só com direito pra isso.
- Fechar o documento, fechar o programa ou abrir outro PDF com
  edição não salva pergunta antes:
  trabalho não se perde calado.

Fora de propósito: formas, carimbo, OCR, desenhar formulário e
marca d'água. É um editor enxuto, com finalidade clara.

## Idiomas

Interface completa em **12 idiomas** via **gettext**: português
do Brasil, inglês, espanhol, francês, alemão, italiano,
neerlandês, russo, chinês simplificado, japonês, árabe e
hebraico (os dois últimos com interface espelhada RTL; a folha
continua na orientação do PDF).

Segue o idioma do sistema ou o escolhido em
**Configurações → Idioma**, aplicado na hora, sem reabrir.

Pra traduzir ou corrigir uma tradução: os textos vivem em `po/`
— modelo `po/bigpdfeditor.pot` (msgid em inglês) e um
`po/<idioma>.po` por idioma. Edite o `.po` e rode
`cargo build --release`: o `build.rs` compila os `.mo` pra
`locale/` com o `msgfmt` (pacote `gettext`); sem `msgfmt`, o
build segue e a interface fica em inglês.

## Instalar e rodar (Arch Linux)

```bash
sudo pacman -S --needed rust gtk4 libadwaita poppler-glib librsvg gettext
git clone https://github.com/eltonfabricio10/bigpdfeditor.git
cd bigpdfeditor
cargo run --release -- testes/ficha-ficticia.pdf
```

Sem argumento, abre na tela vazia (Ctrl+O pra abrir um PDF, ou
arraste o arquivo pra janela). A ficha fictícia de `testes/` tem
linhas com rótulo, caixinhas, parágrafos e uma imagem — dá pra
provar a mesa única nela, sem dado real nenhum.

Pra deixar o app no menu, com ícone:

```bash
cargo build --release
install -Dm755 target/release/bigpdfeditor ~/.local/bin/bigpdfeditor
cp -r data/icons/hicolor ~/.local/share/icons/
cp data/applications/br.bigpdfeditor.Editor.desktop ~/.local/share/applications/
cp -r locale/* ~/.local/share/locale/
```

Dependências de propósito poucas: três crates (`gtk4` 0.11,
`libadwaita` 0.9, `lopdf` 0.48), Poppler-GLib pra renderizar a página e
extrair texto com posição, e ícones [Tabler](https://tabler.io/icons)
embutidos (licença MIT, atribuição em `THIRD-PARTY-LICENSES.md`).
Nada é baixado ao abrir o app. Compilar pede Rust 1.92 ou mais
novo (edition 2024); rodar pede GTK 4.10+ e Libadwaita 1.5+ (o Arch atual
está bem acima disso).

## Lançamento (mantenedor)

Igual ao BigPDFView: pacote único no AUR, binário pronto sem
compilar na máquina de quem instala (`yay -S bigpdfeditor`, depois
do primeiro lançamento). Push na `main` que passar na CI lança
patch sozinho; manual em **Actions → Lançamento** (patch/minor/major).
O workflow sobe a versão (`scripts/bump-version.sh`), compila o
tarball binário no GitHub (`scripts/package_release.sh`: binário,
.desktop, ícones, traduções .mo dos 12 idiomas e licença, com
`install.sh`), grava o sha256 no PKGBUILD, cria o GitHub Release e
publica no AUR (`scripts/publish-aur.sh`; preparo único da chave em
`packaging/arch/README.md`). Sem o segredo `AUR_SSH_PRIVATE_KEY`, o
passo do AUR é pulado com aviso, sem falhar o lançamento.

## Atalhos principais

| Atalho | Ação |
|---|---|
| Ctrl+O | Abrir PDF |
| Ctrl+S | Salvar cópia |
| Ctrl+Z / Ctrl+Shift+Z (ou Ctrl+Y) | Desfazer / refazer |
| Tab | Próximo campo (atravessa páginas) |
| Esc | Desselecionar |
| Delete | Apagar imagem selecionada |
| Ctrl+roda do mouse | Zoom onde o cursor está |
| Ctrl+`+` / Ctrl+`-` / Ctrl+`0` | Zoom |
| PageUp / PageDown | Página anterior / próxima |
| F9 | Mostrar/ocultar barra lateral |
| Botão direito | Menu de clique conforme onde clicou |
| Arrastar no branco | Retângulo de seleção (copiar/apagar/mover) |
| Espaço+arrastar ou botão do meio | Rolar a folha (pan) |

## Arquivos grandes

Medido com PDFs fictícios escaneados de 1.000 páginas (imagem
JPEG própria por página, fora do repositório): detectar os
campos da primeira e da última página em ~0,1–0,3 s e salvar a
cópia em 0,55 s (arquivo de 60,5 MB) a 1,50 s (182 MB). Só as
páginas visíveis e vizinhas são renderizadas, com cache de
memória limitado; acima de 16 MB a detecção roda em outra
thread e a folha já aparece enquanto os campos chegam.

## Testes

```bash
cargo test
```

A suíte cobre a mesa única (preencher, reescrever empurrando o
resto, imagem pelo objeto), detecção de campos (AcroForm, linha
desenhada, caixinha, célula de tabela, duas/três colunas),
fonte original reutilizada ou equivalente do sistema embutida
com subset próprio, texto mundial (bidi, CJK, emoji), PDF
cifrado, tradução completa nos 12 idiomas e estresse com
arquivo grande e entrada corrompida.

## Avisos conhecidos no terminal

Rodando pelo terminal pode aparecer ruído do próprio GTK, sem
relação com o documento:

- `Gdk-WARNING **: ... gdk_frame_timings_presented() ...` no
  Wayland — ruído conhecido do GTK com o compositor; aparece até
  em programas oficiais do GNOME. Não afeta o documento.
- Enxurrada de `Gtk-WARNING **: Can't handle >16bit keyvals` /
  `Can't handle Unicode codepoint ...` na abertura — é o GTK
  lendo a tabela de compose (acentos) do sistema pela primeira
  vez; some sozinho nas aberturas seguintes.
- `Xlib: extension "NV-GLX" missing` — sessão X11/XWayland com
  NVIDIA; é do ambiente gráfico, não do app.

## Licença

O BigPDFEditor é software livre: **GPL-2.0 ou posterior**
(GPL-2.0-or-later) — texto completo em [`LICENSE`](LICENSE).
Os ícones Tabler são MIT — ver `THIRD-PARTY-LICENSES.md`.

---

## English summary

**BigPDFEditor** is a lean PDF editor written in Rust with
GTK4/Libadwaita, sibling of the BigPDFView reader. One desk, no
mode switch: click a line or checkbox to fill it in (Tab to the
next field, X in checkboxes, today's date and a saved signature
in one click, saved personal data suggested — never filled in
silently — and kept only on your computer); click a paragraph to
rewrite it as a single block that wraps at the margin and pushes
the rest down; click an image to move, resize, delete or replace
it. Continuous scrolling, a formatting bar that either floats by
the text or stays fixed at the top, undo/redo, and saving always
writes a flattened copy — **the original is never overwritten**
and the PDF's own permissions are respected per action.
Password-protected PDFs open with the password and the copy is
re-encrypted with the same password and permissions by default.

The interface is fully translated into 12 languages via gettext
(including Arabic and Hebrew with RTL). No paid subscription, no
daily limit, no watermark. **Status: alpha, in real-world
testing.** Build on Arch Linux with
`sudo pacman -S --needed rust gtk4 libadwaita poppler-glib librsvg gettext`
and `cargo run --release`. Licensed under GPL-2.0-or-later
(see `LICENSE`); Tabler icons are MIT.
