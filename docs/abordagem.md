# Abordagem do BigPDFEditor

Decidida por Elton em 2026-12-26. PDF é folha impressa que se
remenda com precisão, não documento de Word: ele guarda letra
desenhada em posição fixa, não parágrafo corrido.

Prioridade máxima, nas palavras do Elton: **reconhecimento
aguçado pelo motor e preenchimento/edição profissional** — o
problema que mais acontece é abrir a edição e o texto se
bagunçar. Só abrir, antes de digitar qualquer coisa, não pode
mudar fonte, tamanho, cor, espaçamento, quebra, alinhamento,
recuo nem posição: as linhas e posições reconhecidas pelo
motor são a verdade inicial, e reflow só depois que o usuário
altera o texto, partindo das métricas originais.

- **Tudo dividido por bloco, bloco a bloco por estilo**
  (Elton, 2026-12-26). A página é dividida em blocos e o
  bloco é a unidade de reconhecimento, seleção e edição:
  título é um bloco, item de lista outro; rótulo e campo
  não se fundem com o parágrafo vizinho; célula, legenda,
  cabeçalho, rodapé e número de página são blocos próprios.
  Dentro do parágrafo, **normal, negrito, tamanho, peso e
  tipo de fonte separam bloco** — decisão do Elton depois
  de testar o bloco inteiro com trechos dentro na v1.0.39
  (“tava melhor bloco a bloco”): o parágrafo justificado
  com recuo abria quebrado no editor. A divisão é
  **partição sem sobreposição**: segmento é (linha,
  estilo) contíguo, linhas inteiras vizinhas do mesmo
  estilo fundem num bloco só, linha com outro estilo no
  meio corta a fusão dos dois lados, e nenhum bloco contém
  o outro — o defeito antigo (bloco-mãe mais fragmentos
  sobrepostos, reescrever redesenhando por cima do
  fragmento que ficava na folha) não volta. Sem cobertura
  total dos glifos casados, não particiona: fica o bloco
  inteiro com trechos dentro. Clicar seleciona exatamente
  aquele bloco, sem arrastar o vizinho; abrir a edição
  mexe só no bloco clicado. Empurrão, quando seguro, move
  blocos inteiros abaixo, nunca linha solta de outro
  bloco — e segmento que cresce com vizinho ao lado na
  mesma linha não empurra: avisa a sobreposição. Ao
  abrir, o editor mostra as linhas originais do bloco
  como quebra dura de exibição (`src/reflow/abertura.rs`),
  com recuo só na primeira linha de verdade: nada
  requebra antes da primeira tecla, e a quebra de exibição
  volta a espaço no modelo ao sincronizar.
- **Preencher é camada por cima.** Linha, caixinha, data,
  assinatura e dado guardado entram como elementos novos sobre
  a folha, sem apagar nem reescrever o conteúdo original.
- **Corrigir palavra é remendo no lugar.** Mesma fonte, mesmo
  tamanho, mesma posição. Se a letra nova não existe na fonte
  embutida, sai em equivalente parecida e a tela avisa.
- **Reescrever parágrafo reconstrói só aquele bloco.** O bloco
  antigo sai de verdade e o novo quebra na margem dele.
  **Empurra só quando for seguro** (decisão do Elton,
  2026-12-26, substituindo o empurrão zero de 2026-12-25):
  coluna única de blocos de texto empilhados com respiro
  claro, sem imagem, tabela, campo, coluna lateral, nota ou
  rodapé no caminho — aí crescer empurra os vizinhos abaixo e
  encolher puxa pra cima, pelo mesmo delta na prévia, no
  editor e na cópia salva. Qualquer dúvida mantém o
  comportamento anterior: edita no lugar, excesso desce
  dentro do bloco, estouro vai pra página nova, e cabeçalho,
  rodapé e número de página nunca se mexem. A classificação
  mora em `src/reflow/empurra.rs` e é conservadora: na
  dúvida, não empurra.
- **Caso difícil para em vez de bagunçar.** Texto girado não
  vira bloco editável; célula de tabela não vira parágrafo;
  bloco em coluna edita só dentro da coluna dele.
- **Uma fonte só da verdade visual.** Editor, prévia e cópia
  salva usam a mesma conta de métrica, quebra e posição
  (`src/reflow/delta.rs` e `src/reflow/empurra.rs`); duplicar
  a conta faz o texto pular ao salvar.
- **Escopo congelado.** Nada de recurso novo até Preencher e
  Editar firmarem nos documentos reais. Recurso existente não
  se remove por escopo sem decisão do Elton.
- **Bug vira teste antes da correção**, lote pequeno com causa
  provada, e nada é declarado pronto sem prova. Push na main
  lança release: só com o sim do Elton.

Sobreposição nunca é silenciosa (Elton, 2026-12-26, diante
do Gabarito sem aviso): se o bloco cresceu, o empurrão foi
recusado por segurança e o crescimento alcança conteúdo
abaixo, o rodapé avisa curto — “O texto cresceu e ficou
sobre o conteúdo abaixo. Encurte o texto ou mova o bloco.”,
traduzido nos 12 idiomas — e a moldura do bloco fica
vermelha. O aviso aparece quando a situação surge e some
quando encolhe, desfaz ou troca de bloco; empurrão aplicado,
crescimento que cabe no respiro e edição sem crescer não
avisam. A decisão é a mesma de `src/reflow/empurra.rs`
(`sobrepoe_vizinho`), sem critério duplicado na interface.
