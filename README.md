# BigPDFEditor

Editor de PDF enxuto em Rust + GTK4, irmão do BigPDFView.
**Uma mesa só** — preencher é função do editar, sem trocar de modo:
o clique decide pelo que está embaixo.

- Clicou na **linha/caixinha** — preenche: digita alinhado, Tab pula
  pra próxima, X nas caixinhas, data de hoje num clique, assinatura
  guardada num clique (fundo branco vira transparente) e dados
  guardados sugeridos pelo rótulo do campo, sem preencher escondido.
- Clicou no **parágrafo** — reescreve como bloco único: quebra na
  margem, empurra o resto pra baixo (ou puxa pra cima), estouro
  continua em página nova, palavra gigante quebra sem vazar.
  Enter só quebra a linha, sem respiro extra.
- Clicou na **imagem** — mover, redimensionar, apagar, substituir;
  inserir imagem nova pela barra de ferramentas.
- Clicou em **área vazia** — cria um campo de texto ali (se sair
  sem escrever, ele some sem deixar mancha).

Clique ambíguo (campo colado em texto): o campo ganha prioridade.
A permissão do PDF manda por ação: se ele só permite preencher,
clicar num parágrafo avisa curto e não edita, e vice-versa.

Formatação enxuta (fonte, tamanho, cor, negrito; no parágrafo
também itálico, sublinhado e alinhamento), com a barra nos dois jeitos,
escolhível em Configurações: só aparece ao clicar no texto (padrão)
ou fixa no topo. É uma barra só, reutilizada.

Sem suíte carregada: nada de formas, carimbo, OCR, desenhar
formulário, marca d'água, assinatura paga ou limite diário.
Respeita a permissão do PDF e **nunca sobrescreve o original**:
salvar é sempre uma cópia achatada.

**Estado: fase de testes reais.** Tradução completa e auditoria
profunda (bugs, uso e desempenho) feitas e corrigidas; agora é
testar com PDFs reais do uso diário e ajustar o que aparecer.

## Idiomas

Interface completa em 12 idiomas: português do Brasil, inglês,
espanhol, francês, alemão, italiano, neerlandês, russo, chinês
simplificado, japonês, árabe e hebraico (os dois últimos com a
interface espelhada RTL; a folha continua na orientação do PDF).

Na primeira vez segue o idioma do sistema (`LC_ALL`/`LANG`). Pra
trocar: **Configurações → Idioma** — "Automático (sistema)" ou um
idioma pelo nome na própria língua. Aplica na hora, sem reabrir, e
fica guardado na configuração local. O formato da data de hoje
acompanha o idioma (ex.: inglês `mm/dd/yyyy`, alemão `dd.mm.jjjj`)
se você não tiver definido um formato próprio.

Adicionar um idioma novo: copie `src/idioma/pt_br.rs` pra um
arquivo novo (ex.: `src/idioma/pl.rs`), traduza os textos mantendo
os marcadores `{nome}`, registre em `src/idioma/mod.rs` (variante
no enum, `codigo`, `nome_nativo`, `textos`) e rode `cargo test` —
o teste de completude acusa texto faltando, vazio ou marcador
diferente. Sem dependência nova: catálogos são tabelas constantes
embutidas, só o idioma escolhido é usado.

## Atalhos

Ctrl+O abrir · Ctrl+S salvar cópia · Ctrl+Z desfazer ·
Ctrl+Shift+Z ou Ctrl+Y refazer · Tab/Enter próximo campo ·
Esc desseleciona · Delete apaga imagem selecionada ·
Ctrl+`+`/`-`/`0` zoom · PageUp/PageDown troca de página.

Fechar a janela ou abrir outro PDF com edição não salva pergunta
antes — trabalho não se perde calado. PDF com senha pede a senha
ao abrir.

## Dependências (Arch Linux)

```bash
sudo pacman -S --needed rust gtk4 libadwaita poppler-glib librsvg gettext
```

- `gtk4` + `libadwaita` — interface
- `poppler-glib` — renderizar a página e extrair texto com posição
  (mesma família do BigPDFView; ligação FFI própria, só o usado)
- `librsvg` — carregar os ícones SVG embutidos

Crates (só três, de propósito):

- `gtk4` 0.9 e `libadwaita` 0.7 — casadas entre si, compilam com
  GTK 4.14+/Libadwaita 1.5+ e no Arch atual
- `lopdf` 0.34 — escrever a cópia do PDF, puro Rust

## Compilar e rodar

```bash
cargo run --release -- testes/ficha-ficticia.pdf
```

Sem argumento, abre vazio (Ctrl+O pra abrir um PDF).

## Testar

```bash
cargo test
cargo run --example gerar_pdf_teste -- testes/ficha-ficticia.pdf
```

A ficha fictícia (dados inventados) tem linhas com rótulo, caixinhas,
dois parágrafos e uma imagem — dá pra provar a mesa única nela.
São 106 testes: os do núcleo cobrem Enter só quebrando a linha, Enter
duplo, palavra gigante sem vazar, parágrafo crescendo,
desfazer/refazer, configurações e sugestão por rótulo, assinatura
branco→transparente, detecção de campos/caixinhas/blocos, cópia
preenchida sem tocar o original, recusa de sobrescrever o original e
parágrafo editado empurrando o seguinte com estouro pra página nova.
Os de `tests/limites.rs` provam as correções dos limites da primeira
entrega: linha e tabela vetoriais abaixo do parágrafo descem junto
(e vão pra página nova no estouro, sem duplicar), fonte original
embutida é reutilizada e fonte do sistema é embutida quando precisa
(acentos pt-BR extraíveis), detecção de AcroForm, underscores, linha
desenhada, caixinha vetorial e célula de tabela, e imagem original
movida/apagada/substituída pelo objeto, sem recorte raster.
`tests/idioma.rs` prova os 12 catálogos completos, a escolha
automática/manual e o formato de data por idioma.
`tests/auditoria.rs` é o estresse da auditoria: config e content
stream com lixo (fuzz leve), PDF corrompido/vazio, 300 páginas,
palavra de 100 mil caracteres, emoji/CJK, histórico longo, cópia
que não sobrescreve o original nem por link, página rotacionada.

## Roteiro de teste (fase de testes reais)

1. Rode com a ficha fictícia e percorra: preencher nome (sugestão),
   Tab entre campos, X nas caixinhas, data de hoje, assinatura,
   clicar num parágrafo e reescrever (Enter só quebra a linha),
   formatar, barra nos dois jeitos, salvar a cópia e abrir a cópia
   pra conferir.
2. Troque o idioma em Configurações (ex.: alemão, árabe) e repita
   um trecho rápido.
3. Abra um PDF real seu (formulário de verdade): confira detecção
   dos campos, preencha, salve a cópia e compare com o original.
4. Edite um parágrafo de um documento real e confira o que desceu
   junto na cópia (linhas, tabelas, imagens).
5. Anote o que ficar bagunçado ou difícil — é isso que a fase de
   testes reais quer achar.

## Arquitetura (módulos pequenos)

Núcleo sem interface (`src/`, testável sem tela):

- `modelo.rs` — campos, caixinhas, blocos, imagens, formatação
- `reflow.rs` — quebra de texto na margem (Enter, palavra gigante)
- `historico.rs` — desfazer/refazer por retratos pequenos do estado
- `config.rs` — configurações locais em texto simples
  (`~/.config/bigpdfeditor/config.txt`)
- `deteccao.rs` — campos/caixinhas/blocos a partir do texto extraído
- `deteccao_pdf.rs` — AcroForm, underscores, linhas/caixinhas
  desenhadas e células de tabela, a partir da estrutura do PDF
- `conteudo.rs` — grupos de operadores do content stream da página
  (texto, caminho, imagem, recorte) com posição, pra deslocar o
  conteúdo abaixo do parágrafo editado
- `fonte.rs` — fonte original do bloco: reutilizar quando a
  codificação cobre os caracteres novos
- `fonte_sistema.rs` — fonte equivalente do sistema (fontconfig)
  embutida na cópia com ToUnicode e larguras reais
- `pdf_copia.rs` — salvar a cópia achatada (overlay + reflow)
- `cifrado.rs` — PDF protegido: autenticar, descriptografar em
  memória, recifrar a cópia com a mesma senha/permissões
- `subset_fonte.rs` — subset próprio de fonte TTF e CFF/OTF
- `texto_mundial.rs` — bidi/shaping e emoji colorido (Type3)
- `imagem_inline.rs` — imagem inline do content stream pelo objeto
- `copia_desenho.rs` — desenho da cópia e gerenciador de fontes
- `pdf_teste.rs` — gera a ficha fictícia
- `assinatura.rs`, `data.rs` — fundo transparente, data de hoje
- `idioma/` — catálogos tipados dos 12 idiomas, um arquivo por idioma

Interface (`src/ui/`):

- `janela.rs` — janela, folha (mesa única) e atualização da tela
- `clique.rs` — clique/arrasto na folha, Tab entre campos
- `tela.rs` — desenho da folha e cache de páginas
- `acoes.rs` — data, assinatura, imagem, salvar, configurações
- `barra.rs` — barra de formatação (uma só, dois jeitos)
- `poppler.rs` — FFI mínimo do Poppler-GLib
- `icones.rs` — ícones Tabler embutidos, cor do tema, com cache
- `dialogos.rs` — confirmação de saída sem salvar e senha do PDF

## Decisões de desempenho

- Só a página atual é desenhada; páginas renderizadas ficam num
  cache com limite de memória (192 MB), descartando as mais antigas.
- Páginas vizinhas são pré-renderizadas em outra thread.
- Salvar a cópia roda em outra thread; a tela não trava.
- Digitar no parágrafo tem debounce de 120 ms pro reflow; o redesenho
  é só da folha.
- Desfazer guarda só o estado editável (campos/blocos/imagens),
  nunca o documento inteiro.
- Widgets reutilizados: a barra de formatação nasce uma vez e só
  muda de lugar; entrada de campo e editor de bloco são únicos.
- Release com `opt-level=3`, LTO fino, um codegen-unit e strip.

## Arquivos grandes (estresse medido)

Medido com PDFs fictícios escaneados (imagem JPEG própria por
página + campo "Nome:"), 1.000 páginas cada, fora do pacote:

| arquivo | detectar pág. 1 | detectar pág. 1000 | salvar cópia | RSS pico |
|---|---|---|---|---|
| 60,5 MB | 0,10 s | 0,10 s | 0,55 s | 142 MB |
| 182 MB | 0,29 s | 0,26 s | 1,50 s | 379 MB (salvar) |

Render da página pelo Poppler: ~1,0 s a 100 dpi, ~2,8 s a 300 dpi
(zoom alto). Abrir não trava: acima de 16 MB a detecção da página
roda em outra thread (status "Detectando os campos da página…"),
a folha já aparece e os campos chegam; salvar mostra percentual.
O que foi otimizado depois de medir: detecção carrega a estrutura
sem os bytes das imagens/fonte embutida (RSS da detecção de 385 MB
pra 199 MB no arquivo de 182 MB), detecção + herança de fonte numa
carga só, e o filtro de carga não clona mais o documento inteiro.

Reproduzir (gera fora do pacote, dados fictícios):

```bash
# gerador: página escaneada fictícia, JPEG próprio por página
python3 scripts/gerar_estresse.py estresse-200mb.pdf 1000 1240 80
cargo run --release --example medir_estresse -- estresse-200mb.pdf
```

Parâmetros acima: 1.000 páginas, imagem de 1240 px, JPEG
qualidade 80 ≈ 182 MB; 500 px/qualidade 70 ≈ 60 MB. Os PDFs de
estresse gerados não entram no pacote.

## Limites que restam (depois das correções)

Corrigidos e provados em teste: fonte do sistema embutida com
subset próprio TTF e CFF/OTF (charset pré-definido, seac e
aritmética de pilha de CharString inclusos; fonte inteira só como
reserva sinalizada no status); texto mundial com bidi/shaping
(árabe, hebraico, CJK e emoji colorido CBDT/sbix no mesmo campo,
extração exata); detecção em duas/três colunas com Tab por coluna,
linha de observações de largura total com rótulo forte, calha
estreita e coluna pequena com evidência; imagem inline movida/
apagada/substituída pelo objeto, bytes idênticos; PDF cifrado
(RC4, AESV2, AESV3) salva cópia recifrada com a mesma senha e
permissões por padrão, ou sem senha só por escolha explícita de
quem tem a senha de dono; prévia na tela desloca desenho vetorial
e imagem original igual à cópia, inclusive atravessando o corte e
cruzando a margem de baixo; editor quebra a linha com a mesma
fonte e medida da cópia.

O que ainda resta é regra do documento, da fonte ou do sistema —
não limite do app — e a tela explica quando acontece:

- Fonte com fsType restrito: a licença da fonte veda embutir;
  o app avisa e usa fonte padrão do PDF.
- Caractere que nenhuma fonte do sistema tem: sai o glifo vazio
  da fonte, mas o texto continua extraível (ActualText) e o
  status avisa.
- Permissão do PDF: se ele não permite modificar/preencher, ou
  tirar a senha sem ser dono, o app respeita e não salva assim.
- Proteção por certificado ou esquema fora do padrão
  (não-Standard, V=3, StrF /Identity que o Poppler não abre):
  recusa com aviso claro, sem corromper nada.
- Fonte só COLR/CFF2 sem contorno aproveitável: cai pra fonte
  equivalente do sistema sinalizada no status.
- Detecção de desenho ambíguo continua heurística por natureza
  (eixo de gráfico, separador de seção): os critérios pedem
  evidência, e clicar na folha cria o campo onde não detectou.
- Em teste real na máquina Arch/Wayland do autor (2026-12-21):
  barra de formatação transparente no tema escuro, folha fora do
  centro, campo fantasma ao clicar sem escrever — corrigidos.

## Avisos no terminal (Gdk-WARNING de frame timings)

Rodando pelo terminal no Wayland pode aparecer, de vez em quando:

    Gdk-WARNING **: Duplicate call to gdk_frame_timings_presented()
    with different values: presentation time is ... off from expected
    Gdk-WARNING **: gdk_frame_timings_presented() called on discarded frame.

Isso é ruído conhecido do próprio GTK com o compositor Wayland
(o relógio de quadros recebe duas confirmações de apresentação do
mesmo quadro), não defeito do BigPDFEditor: o mesmo aviso aparece
em programas oficiais do GNOME, como o gnome-calculator e o
gtk4-demo, sem nenhum código nosso envolvido. Não afeta o
documento, não perde edição e não precisa fazer nada — pode
ignorar. O app não usa tick callback nem redesenha em loop; só
desenha quando algo muda.

Outros dois ruídos de ambiente, também sem relação com o app:

- `Gtk-WARNING **: Can't handle >16bit keyvals` / `Can't handle
  Unicode codepoint ...` em enxurrada na abertura: é o GTK
  lendo a tabela de compose (acentos) do sistema pela primeira
  vez — ou depois de atualização do GTK/locale que invalida o
  cache em `~/.cache/gtk-4.0/compose`. Provado com um programa
  GTK mínimo de uma janela e um campo: mesmos 885 avisos na
  primeira vez, zero nas seguintes. Some sozinho.
- `Xlib: extension "NV-GLX" missing on display ":0"`: sessão
  X11/XWayland com driver NVIDIA sem a extensão GLX da NVIDIA;
  o GTK cai pro caminho comum de renderização. É do ambiente
  gráfico, não do app; no Wayland nativo nem aparece.

## Tradução (gettext)

Textos em `po/`: modelo `po/bigpdfeditor.pot` (msgid em
inglês) e um `po/<idioma>.po` por idioma. Pra traduzir,
edite o `.po` do idioma e rode `cargo build --release` — o
`build.rs` compila os `.mo` pra `locale/` com o `msgfmt`
(pacote `gettext` no Arch); sem `msgfmt`, o build segue e a
interface fica em inglês. Instalando no Arch:

    cp -r locale/* ~/.local/share/locale/

## Ícone e atalho no menu (Arch)

    cp -r data/icons/hicolor ~/.local/share/icons/
    cp data/applications/br.bigpdfeditor.Editor.desktop ~/.local/share/applications/
    install -Dm755 target/release/bigpdfeditor ~/.local/bin/bigpdfeditor

## Próximos passos sugeridos

1. Testar em PDFs reais do uso diário e ajustar a detecção.
2. Empacotar (PKGBUILD/AUR) quando o autor mandar.

## Licença

A decidir pelo autor. Ícones Tabler sob licença MIT — ver
`THIRD-PARTY-LICENSES.md`.
