<p align="center">
  <img src="data/icons/hicolor/scalable/apps/br.bigpdfeditor.Editor.svg" width="128" alt="Ícone do BigPDFEditor">
</p>

<h1 align="center">BigPDFEditor</h1>

<p align="center">
  Editor de PDF enxuto em Rust + GTK4/Libadwaita, com motor
  PDFium, feito pra preencher
  e editar documento sem suíte carregada, sem assinatura paga,
  sem limite diário e sem marca d'água.
</p>

<p align="center">
  <em>English summary at the <a href="#english-summary">end of this file</a>.</em>
</p>

Irmão do **BigPDFView** (leitor leve focado em imprimir), o
BigPDFEditor tem **duas mesas**, Preencher e Editar, com seletor
na barra de cima: cada mesa só acerta os alvos dela (campo e
caixinha no Preencher; parágrafo, imagem do documento e forma
no Editar; imagem colocada, como a assinatura, mexe nas duas).

> **Estado: alpha, em testes reais.** O app já faz o trabalho
> principal e tem suíte de testes, mas ainda está sendo ajustado
> com PDFs reais do uso diário. Use a cópia salva, confira o
> resultado — o original só é sobrescrito se você pedir
> "Salvar no original" e confirmar.

A abordagem do projeto — folha remendada com precisão,
escopo congelado até Preencher e Editar firmarem — está em
[`docs/abordagem.md`](docs/abordagem.md).

## O que ele faz

- **Na mesa Preencher, clicou na linha ou na caixinha — preenche.** Digita alinhado
  na linha, Tab pula pra próxima, X nas caixinhas, data de hoje
  num clique, assinatura guardada como imagem num clique (fundo
  branco vira transparente) e dados guardados (nome, endereço,
  telefone…) sugeridos pelo rótulo do campo — sugestão visível,
  nunca preenchida escondido. Tudo guardado só no seu computador.
- **Na mesa Editar, clicou no texto — reescreve bloco a bloco.**
  Normal, negrito, tamanho, peso e tipo de fonte são blocos
  separados, vizinhos sem um cobrir o outro: clicar no negrito
  edita só o negrito, clicar no normal edita só o normal, e abrir
  a edição não bagunça quebra, recuo nem justificação. Bloco de
  linhas inteiras quebra na margem e empurra o resto pra baixo
  quando é seguro (ou puxa pra cima ao encolher); o que estoura
  continua em página nova e palavra gigante quebra sem vazar.
  Enter só quebra a linha, sem respiro extra. Clicar pra editar
  não muda tamanho, tipo nem cor da letra — só muda se você mudar
  no painel.
- **Clicou na imagem — mexe.** Mover, redimensionar, apagar e
  substituir a imagem que já está no PDF, e inserir imagem nova.
  Dimensionar até a borda da página tem encaixe leve: encosta
  perto da borda e solta ao continuar arrastando, com a alça
  seguindo o cursor — sem ímã prendendo.
- **Forma e caixa de texto nascem onde você clica.** Inserir
  forma (retângulo, elipse, linha, seta, triângulo) ou caixa de
  texto pelo menu Inserir ou pelo clique direito arma o modo;
  o próximo clique na folha coloca a forma centrada no ponto
  clicado, ou cria a caixa ali, já selecionada e digitando
  (1 clique move, 2 cliques edita; Esc cancela antes de
  colocar). Inserir imagem pede o arquivo e coloca no meio da
  página, ou substitui a imagem selecionada. Linha vetorial
  que já está no PDF (separador, sublinhado, borda de tabela)
  não é alvo de clique: ela vira elemento quando o retângulo
  de seleção (arrastar no branco, mesa Editar) a pega — aí
  move, redimensiona, muda cor/espessura e apaga, sem duplicar
  o original na cópia.
- **Clicou em área em branco — não acontece nada.** Editor só
  abre onde já tem campo, texto ou imagem.
- **Preencher e reescrever não se misturam:** campo de
  preenchimento tem fundo azul; parágrafo editável tem contorno
  laranja tracejado, sem fundo. Cada mesa só enxerga os alvos
  dela no clique, no hover, no arrasto e no clique direito;
  trocar de mesa limpa a seleção.
- **Barra de cima numa linha só**, nesta ordem: Menu, Abrir,
  Salvar cópia, seletor Preencher/Editar, Desfazer/Refazer,
  Data, Assinatura, lupa−, percentual, lupa+, página
  anterior/atual/total/próxima e mostrar/ocultar a lateral —
  tudo nomeado ou com dica (a dica cita o atalho). O **menu é
  agrupado**: Arquivo (abrir, salvar cópia, salvar no
  original, fechar documento, sair), Editar (desfazer, refazer,
  copiar, colar, apagar selecionados, apagar campo,
  configurações), Inserir (caixa de texto, imagem, forma),
  Página (inserir página em branco, girar, duplicar, apagar,
  margens), Exibir (zoom, posição da lateral, mostrar/ocultar
  lateral F9, tema) e Ajuda (atalhos, como usar, sobre). A
  barra clássica Arquivo|Editar|… no topo é alternativa ao
  botão menu (Configurações).
- **Rolagem contínua:** as páginas ficam empilhadas e rolar
  atravessa de uma pra outra, sem botão de trocar página.
- **Painel lateral de edição**, à direita da folha, com nome em
  cada opção: campo selecionado mostra o de preencher (Fonte,
  Tamanho, Cor, negrito/itálico/sublinhado, alinhamento,
  aplicar em todos, dados guardados nomeados e limpar campo);
  parágrafo mostra o de reescrever (também espaçamento entre
  linhas, recuo da primeira linha e o nome real da fonte
  original); imagem mostra girar, tamanho exato em cm, recortar,
  brilho/contraste/saturação, preto e branco, transparência,
  sombra, propriedades, substituir e apagar; sem seleção, na
  mesa Preencher os dados guardados, e na mesa Editar o
  documento (página: inserir em branco, girar, duplicar,
  apagar; layout: margens em cm). Inserir caixa/forma/imagem
  mora no menu Inserir e no clique direito, não na lateral.
  **Alinhar na folha** (centro, margens, topo e base) vale pra
  imagem e parágrafo, com guias de encaixe ao arrastar. Sem
  documento, painel nenhum na tela vazia. A lateral pode ser
  ocultada (botão na barra de cima, menu ou **F9**) e ficar à
  esquerda ou à direita (Configurações).
  A lateral é pilha de cartões por contexto — Preencher
  (Fonte, Cor, Dados), Editar texto (Fonte, Cor, Parágrafo,
  Posição), Imagem (Geometria, Cor, Efeitos, Propriedades) e
  Documento (Página, Layout). Clique direito mostra só o que
  vale pro alvo clicado. Lupa é só zoom: tamanho de fonte é
  o controle **Tamanho**, com −/+ nomeados na lateral.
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
- **Desfazer/refazer**, **salvar cópia achatada** (pronta pra
  imprimir ou mandar) e **salvar no original** (Arquivo ou
  Ctrl+Shift+S, sempre com confirmação). No salvar, um caminho
  por vez: corrigir
  uma palavra no lugar (mesma fonte, tamanho, cor e posição)
  vai pelo motor PDFium, preservando a fonte original do
  documento; preencher, reescrever parágrafo empurrando o
  resto, mexer em imagem/página e PDF com senha vão pelo
  escritor próprio. Se a letra nova não existir na fonte
  original, ela sai numa fonte equivalente e a tela avisa —
  nunca some em silêncio.

No clique ambíguo (campo colado em texto), o campo ganha
prioridade — preencher é o uso pesado.

## Respeito ao documento

- **O original só muda se você mandar.** O padrão é salvar
  uma cópia; "Salvar no original" pede confirmação, escreve
  num temporário na mesma pasta, valida reabrindo e só então
  substitui o arquivo de uma vez — se algo falhar no meio, o
  original fica intacto. Arquivo só-leitura ou que mudou no
  disco desde a abertura é recusado.
- **A permissão do PDF manda, por ação:** se o documento só
  permite preencher, clicar num parágrafo avisa curto e não edita
  — e vice-versa.
- **PDF com senha** pede a senha ao abrir; a cópia (ou o
  original salvo) sai recifrada com a mesma senha e
  permissões por padrão. Tirar a senha só por escolha
  explícita, e só com direito pra isso.
- Fechar o documento, fechar o programa ou abrir outro PDF com
  edição não salva pergunta antes:
  trabalho não se perde calado.

Fora de propósito: carimbo, OCR, desenhar formulário e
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
build avisa, segue e a interface fica em inglês — e a suíte
pula, com aviso, só as conferências que leem o `.mo`
compilado, sem ficar vermelha por falta de gettext.

## Instalar e rodar (Arch Linux)

O motor de PDF é o **PDFium** (biblioteca livre do Chromium,
BSD-3-Clause), carregado em tempo de execução. Não há pacote
dele nos repositórios oficiais do Arch, então o lançamento
embute a `libpdfium.so` (~8,0 MB) no tarball, em
`lib/bigpdfeditor/` — instalado, o app fica em **~11 MB**
(binário ~3 MB + motor). Quem instala pelo AUR ou pelo tarball
não precisa baixar nada à parte. Quem compila do fonte baixa a
mesma cópia pinada (versão e sha256 conferidos) com um script —
o binário não mora no repositório:

```bash
sudo pacman -S --needed rust gtk4 libadwaita adwaita-fonts librsvg gettext curl
git clone https://github.com/eltonfabricio10/bigpdfeditor.git
cd bigpdfeditor
bash scripts/baixar-pdfium.sh   # baixa pra pdfium/ (fora do git)
BIGPDFEDITOR_PDFIUM=$PWD/pdfium/libpdfium.so \
  cargo run --release -- testes/ficha-ficticia.pdf
```

O app procura a lib nesta ordem: `$BIGPDFEDITOR_PDFIUM`, ao lado
do executável, `../lib/bigpdfeditor/libpdfium.so`,
`/usr/lib/bigpdfeditor/` e a lib do sistema — ou seja, com uma
libpdfium do sistema instalada, nem o script é preciso. Rodando
do clone, a variável é o caminho; instalado, o
`../lib/bigpdfeditor/` resolve sozinho.

Sem argumento, abre na tela vazia (Ctrl+O pra abrir um PDF, ou
arraste o arquivo pra janela). A ficha fictícia de `testes/` tem
linhas com rótulo, caixinhas, parágrafos e uma imagem — dá pra
provar as duas mesas nela, sem dado real nenhum.

Pra deixar o app no menu, com ícone:

```bash
cargo build --release
install -Dm755 target/release/bigpdfeditor ~/.local/bin/bigpdfeditor
install -Dm755 pdfium/libpdfium.so ~/.local/lib/bigpdfeditor/libpdfium.so
cp -r data/icons/hicolor ~/.local/share/icons/
cp data/applications/br.bigpdfeditor.Editor.desktop ~/.local/share/applications/
cp -r locale/* ~/.local/share/locale/
```

Dependências de propósito poucas: três crates (`gtk4` 0.11,
`libadwaita` 0.9, `lopdf` 0.48), o PDFium embutido pra
reconhecer, renderizar e editar o documento (BSD-3-Clause,
avisos em `THIRD-PARTY-LICENSES.md` e instalados junto em
`share/licenses/bigpdfeditor/pdfium/`), e ícones
[Tabler](https://tabler.io/icons) embutidos (licença MIT).
Nada é baixado ao abrir o app — o único download é o do motor,
uma vez, ao compilar do fonte (ou nenhum, no tarball/AUR, onde
ele já vem dentro). Compilar pede Rust 1.92 ou mais
novo (edition 2024); rodar pede GTK 4.10+ e Libadwaita 1.5+ (o Arch atual
está bem acima disso).

## Lançamento (mantenedor)

Igual ao BigPDFView: pacote único no AUR, binário pronto sem
compilar na máquina de quem instala (`yay -S bigpdfeditor`, depois
do primeiro lançamento). Push na `main` que passar na CI lança
patch sozinho; manual em **Actions → Lançamento** (patch/minor/major).
O workflow sobe a versão (`scripts/bump-version.sh`), compila o
tarball binário no GitHub (`scripts/package_release.sh`: binário,
motor PDFium em `lib/bigpdfeditor/` baixado pinado com sha256
conferido por `scripts/baixar-pdfium.sh`, .desktop, ícones,
traduções .mo dos 12 idiomas e licenças, com `install.sh`;
~11 MB instalado), grava o sha256 no PKGBUILD, cria o GitHub Release e
publica no AUR (`scripts/publish-aur.sh`; preparo único da chave em
`packaging/arch/README.md`). Sem o segredo `AUR_SSH_PRIVATE_KEY`, o
passo do AUR é pulado com aviso, sem falhar o lançamento.

## Atalhos principais

| Atalho | Ação |
|---|---|
| Ctrl+O | Abrir PDF |
| Ctrl+S | Salvar cópia |
| Ctrl+Shift+S | Salvar no original (com confirmação) |
| Ctrl+Z | Desfazer (também digitando) |
| Ctrl+Shift+Z ou Ctrl+Y | Refazer (também digitando) |
| Ctrl+C | Copiar texto/área selecionada (digitando, copia o texto digitado) |
| Ctrl+V | Colar texto ou imagem (digitando, cola dentro do texto) |
| Delete | Excluir o item selecionado; no Preencher, limpar campo/caixinha (digitando, apaga texto) |
| Shift+Delete | Excluir o campo inteiro |
| Tab / Shift+Tab | Próximo / campo anterior (digitando ou com campo selecionado) |
| Enter num campo | Próximo campo |
| Enter recortando | Confirmar o recorte (Esc cancela) |
| Ctrl+`+` / Ctrl+`-` | Aumentar / diminuir o zoom |
| Ctrl+`0` | Restaurar o zoom para 100% |
| Ctrl+`2` | Ajustar à largura |
| Ctrl+roda do mouse | Zoom onde o cursor está |
| PageUp / PageDown | Página anterior / próxima (fora da digitação) |
| F9 | Mostrar/ocultar barra lateral |
| F1 | Como usar |
| Esc | Cancelar inserção/recorte, ou limpar a seleção |
| Ctrl+Q | Sair |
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
bash scripts/baixar-pdfium.sh
BIGPDFEDITOR_PDFIUM=$PWD/pdfium/libpdfium.so cargo test
```

A suíte cobre as duas mesas (preencher, reescrever empurrando o
resto, imagem pelo objeto), detecção de campos (AcroForm, linha
desenhada, caixinha, célula de tabela, duas/três colunas),
fonte original reutilizada ou equivalente do sistema embutida
com subset próprio, texto mundial (bidi, CJK, emoji), PDF
cifrado, tradução completa nos 12 idiomas e estresse com
arquivo grande e entrada corrompida.

Antes de subir, a consolidação roda a GUI de verdade em tela
virtual e mede o reconhecimento de objetos:

```bash
cargo build
python3 scripts/teste-gui.py          # cenários sintéticos
python3 scripts/teste-gui.py --reais  # + PDFs reais locais
BIGPDFEDITOR_PDFIUM=$PWD/pdfium/libpdfium.so \
  cargo run --example medir_reconhecimento -- arquivo.pdf
```

## Avisos conhecidos no terminal

Rodando pelo terminal pode aparecer ruído do próprio GTK, sem
relação com o documento:

- `Gdk-WARNING **: ... gdk_frame_timings_presented() ...` no
  Wayland — ruído conhecido do GTK com o compositor; aparece até
  em programas oficiais do GNOME. Não afeta o documento.
- `Pango-WARNING **: ... AdwaitaSans-Regular ...` com arquivo não
  encontrado é outra coisa: falta a fonte da interface
  (`adwaita-fonts` no Arch) ou o cache do fontconfig está
  quebrado. O app cai pra outra fonte do sistema, mas o aviso não
  é escondido; instalar/reinstalar o pacote e atualizar o cache
  (`fc-cache -f`) resolve na origem.
- Enxurrada de `Gtk-WARNING **: Can't handle >16bit keyvals` /
  `Can't handle Unicode codepoint ...` na abertura — é o GTK
  lendo a tabela de compose (acentos) do sistema pela primeira
  vez; some sozinho nas aberturas seguintes.
- `Xlib: extension "NV-GLX" missing` — sessão X11/XWayland com
  NVIDIA; é do ambiente gráfico, não do app.

## Licença

O BigPDFEditor é software livre: **GPL-2.0 ou posterior**
(GPL-2.0-or-later) — texto completo em [`LICENSE`](LICENSE).
O motor PDFium embutido é BSD-3-Clause (com avisos dos
componentes dele) e os ícones Tabler são MIT — ver
`THIRD-PARTY-LICENSES.md`.

---

## English summary

**BigPDFEditor** is a lean PDF editor written in Rust with
GTK4/Libadwaita, sibling of the BigPDFView reader. Two desks,
Fill in and Edit, switched at the top: in Fill in, click a line
or checkbox to fill it in (Tab to the next field, X in
checkboxes, today's date and a saved signature in one click,
saved personal data suggested — never filled in silently — and
kept only on your computer); in Edit, click a paragraph to
rewrite it as a single block that wraps at the margin and pushes
the rest down; a placed image moves in both desks, and an image
can be moved, resized, deleted or replaced. Continuous scrolling, a formatting bar that either floats by
the text or stays fixed at the top, undo/redo, and saving writes
a flattened copy — **the original is only overwritten if you
choose "Save to the original" and confirm** — and the PDF's own
permissions are respected per action.
Password-protected PDFs open with the password and the saved
file is re-encrypted with the same password and permissions by
default.

The interface is fully translated into 12 languages via gettext
(including Arabic and Hebrew with RTL). No paid subscription, no
daily limit, no watermark. **Status: alpha, in real-world
testing.** The PDF engine is **PDFium** (BSD-3-Clause), loaded
at runtime; since Arch has no official PDFium package, the
release tarball embeds `libpdfium.so` (~8 MB) under
`lib/bigpdfeditor/`, for an installed size of ~11 MB. Build on
Arch Linux with
`sudo pacman -S --needed rust gtk4 libadwaita adwaita-fonts librsvg gettext curl`,
then `bash scripts/baixar-pdfium.sh` (pinned version, sha256 checked;
the binary is not committed) and
`BIGPDFEDITOR_PDFIUM=$PWD/pdfium/libpdfium.so cargo run --release`.
Licensed under GPL-2.0-or-later (see `LICENSE`); the embedded
PDFium is BSD-3-Clause and Tabler icons are MIT
(see `THIRD-PARTY-LICENSES.md`).
