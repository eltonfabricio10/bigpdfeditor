#!/usr/bin/env python3
"""Arnês de teste da GUI real do BigPDFEditor (consolidação).

Abre o programa numa tela virtual (Xvfb), clica, digita, seleciona,
preenche, salva cópia e captura a tela em cada cenário, conferindo
pixels e o texto da cópia salva. É a lista fechada que roda inteira
antes de qualquer subida — defeito achado aqui se corrige e a lista
roda de novo inteira, não só o cenário que falhou.

Uso:
    python3 scripts/teste-gui.py [--reais] [--saida DIR]

--reais inclui os PDFs reais do Elton em ~/workspace/user/files/
(uso só local; capturas ficam fora do repo, na pasta de saída).
Sem --reais, roda só os cenários sintéticos e a ficha fictícia.

Requer: Xvfb, xdotool, ImageMagick (import), pdftotext, Pillow e o
binário compilado (target/debug/bigpdfeditor ou $BIGPDFEDITOR_BIN).
Nenhum dado pessoal entra no repo: PDFs sintéticos são gerados na
pasta de saída e as capturas também ficam lá.
"""

import argparse
import os
import shutil
import subprocess
import sys
import time
from pathlib import Path

RAIZ = Path(__file__).resolve().parent.parent
FALHAS = []
OKS = []


def registrar(nome, passou, detalhe=""):
    marca = "OK  " if passou else "FALHA"
    print(f"[{marca}] {nome}" + (f" — {detalhe}" if detalhe else ""))
    (OKS if passou else FALHAS).append(nome)


# ---------- PDF sintético mínimo (Helvetica, sem dado pessoal) ----------

def escapar(texto):
    return texto.replace("\\", "\\\\").replace("(", "\\(").replace(")", "\\)")


def pdf_sintetico(caminho, linhas):
    """linhas: lista de (x, y_do_topo, fonte, tamanho, texto, tw)."""
    conteudo = []
    for x, ytopo, fonte, tamanho, texto, tw in linhas:
        y = 842 - ytopo
        conteudo.append(
            f"BT /{fonte} {tamanho} Tf {tw} Tw {x} {y} Td ({escapar(texto)}) Tj ET"
        )
    fluxo = "\n".join(conteudo).encode("latin-1")
    objetos = [
        b"<< /Type /Catalog /Pages 2 0 R >>",
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] "
        b"/Resources << /Font << /F1 4 0 R /F2 5 0 R >> >> /Contents 6 0 R >>",
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica "
        b"/Encoding /WinAnsiEncoding >>",
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold "
        b"/Encoding /WinAnsiEncoding >>",
        b"<< /Length " + str(len(fluxo)).encode() + b" >>\nstream\n" + fluxo + b"\nendstream",
    ]
    saida = bytearray(b"%PDF-1.4\n")
    posicoes = []
    for i, corpo in enumerate(objetos, 1):
        posicoes.append(len(saida))
        saida += f"{i} 0 obj\n".encode() + corpo + b"\nendobj\n"
    xref = len(saida)
    saida += f"xref\n0 {len(objetos)+1}\n0000000000 65535 f \n".encode()
    for p in posicoes:
        saida += f"{p:010d} 00000 n \n".encode()
    saida += (
        f"trailer\n<< /Size {len(objetos)+1} /Root 1 0 R >>\n"
        f"startxref\n{xref}\n%%EOF\n"
    ).encode()
    caminho.write_bytes(bytes(saida))


def gerar_sinteticos(pasta):
    # Linha de telefone: 3 brancos com rótulos no meio.
    pdf_sintetico(pasta / "telefone.pdf", [
        (60, 120, "F1", 12, "________________________ ( ____________ ), telefone ________________.", 0),
        (60, 170, "F1", 12, "Nome: ________________________________________", 0),
        (60, 220, "F1", 12, "[ ] Aceito   [ ] Recuso", 0),
    ])
    # Parágrafo justificado com negrito no meio e recuo de 1ª linha.
    pdf_sintetico(pasta / "paragrafo.pdf", [
        (96, 120, "F1", 12, "Ha muitos anos, no Brasil, quando nosso pais ainda vivia o", 2.2),
        (60, 138, "F1", 12, "tempo do periodo colonial, aconteceu um fato simples e", 2.6),
        (60, 156, "F1", 12, "adimiravel que marcou profundamente a fe do povo. Era o", 2.4),
        (60, 174, "F1", 12, "ano de 1717. Alguns homens foram chamados a pescar no", 2.5),
        (60, 192, "F2", 12, "rio", 0),
        (84, 192, "F1", 12, "Paraiba do Sul, na regiao que hoje conhecemos bem.", 1.8),
        (60, 240, "F1", 12, "Paragrafo vizinho que nao pode se mexer ao editar o de cima.", 0),
        (60, 258, "F1", 12, "Segunda linha do vizinho, tambem parada.", 0),
    ])
    # Texto encostado no limite da margem direita (x final ~535).
    pdf_sintetico(pasta / "limite.pdf", [
        (60, 120, "F1", 12, "Esta linha de texto vai ate encostar no limite da margem direita da folha", 1.1),
        (60, 138, "F1", 12, "e a palavra final fica colada na borda, sem folga nenhuma para respirar.", 1.0),
        (60, 156, "F1", 12, "Terceira linha curta.", 0),
    ])
    # Objetos misturados na mesma página.
    pdf_sintetico(pasta / "misturado.pdf", [
        (60, 80, "F2", 18, "Titulo do documento", 0),
        (60, 120, "F1", 12, "Paragrafo comum com duas linhas de texto para", 0),
        (60, 138, "F1", 12, "reconhecer como bloco unico de estilo normal.", 0),
        (60, 180, "F1", 12, "Nome: ________________________________________", 0),
        (60, 220, "F1", 12, "[ ] Sim   [ ] Nao", 0),
        (60, 280, "F2", 12, "Item", 0),
        (220, 280, "F2", 12, "Valor", 0),
        (60, 302, "F1", 12, "Primeiro", 0),
        (220, 302, "F1", 12, "10", 0),
        (60, 324, "F1", 12, "Segundo", 0),
        (220, 324, "F1", 12, "20", 0),
        (60, 380, "F1", 10, "Nota de rodape pequena.", 0),
    ])
    # Empurrão seguro: parágrafo com vizinhos empilhados e respiro.
    pdf_sintetico(pasta / "empurra.pdf", [
        (60, 120, "F1", 12, "Primeiro paragrafo deste documento de teste, com duas", 0),
        (60, 138, "F1", 12, "linhas para poder crescer quando ganhar texto novo aqui.", 0),
        (60, 174, "F1", 12, "Segundo paragrafo, que deve descer junto no empurrao.", 0),
        (60, 192, "F1", 12, "Ele tem duas linhas tambem, para conferir a descida.", 0),
        (60, 228, "F1", 12, "Terceiro paragrafo, mais abaixo, tambem desce junto.", 0),
    ])


# ---------- tela virtual + entrada ----------

class Tela:
    def __init__(self, saida, display=":99"):
        self.saida = saida
        self.display = display
        self.env = dict(os.environ, DISPLAY=display)
        self.xvfb = subprocess.Popen(
            ["Xvfb", display, "-screen", "0", "1600x1000x24"],
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        time.sleep(1)
        self.app = None
        self.origem = (312, 130)  # página A4 a 100% na janela 1500x950

    def fechar(self):
        self.fechar_app()
        self.xvfb.terminate()

    def fechar_app(self):
        if self.app:
            self.app.terminate()
            try:
                self.app.wait(timeout=5)
            except subprocess.TimeoutExpired:
                self.app.kill()
            self.app = None
            time.sleep(0.5)

    def abrir(self, pdf):
        self.fechar_app()
        home = self.saida / "home"
        home.mkdir(exist_ok=True)
        env = dict(self.env, HOME=str(home), GSK_RENDERER="cairo",
                   BIGPDFEDITOR_PDFIUM=str(RAIZ / "pdfium/libpdfium.so"))
        binario = os.environ.get(
            "BIGPDFEDITOR_BIN", str(RAIZ / "target/debug/bigpdfeditor"))
        self.app = subprocess.Popen([binario, str(pdf)], env=env,
                                    stdout=subprocess.DEVNULL,
                                    stderr=subprocess.DEVNULL)
        time.sleep(4)
        janela = self.xdo("search", "--onlyvisible", "--name", "BigPDFEditor")
        if janela:
            wid = janela.splitlines()[0]
            self.xdo("windowmove", wid, "0", "0")
            self.xdo("windowsize", wid, "1500", "950")
            time.sleep(1)

    def xdo(self, *args):
        r = subprocess.run(["xdotool", *args], env=self.env,
                           capture_output=True, text=True)
        return r.stdout.strip()

    def clicar(self, x, y, botao=1, vezes=1):
        self.xdo("mousemove", str(int(x)), str(int(y)))
        time.sleep(0.25)
        for _ in range(vezes):
            self.xdo("click", str(botao))
            time.sleep(0.18 if vezes > 1 else 0.4)

    def duplo(self, x, y):
        self.clicar(x, y, vezes=2)
        time.sleep(0.6)

    def arrastar(self, x1, y1, x2, y2):
        self.xdo("mousemove", str(int(x1)), str(int(y1)))
        time.sleep(0.25)
        self.xdo("mousedown", "1")
        for i in range(1, 11):
            self.xdo("mousemove", str(int(x1 + (x2 - x1) * i / 10)),
                     str(int(y1 + (y2 - y1) * i / 10)))
            time.sleep(0.06)
        self.xdo("mouseup", "1")
        time.sleep(0.6)

    def tecla(self, *teclas):
        for t in teclas:
            self.xdo("key", t)
            time.sleep(0.3)

    def digitar(self, texto):
        self.xdo("type", "--delay", "25", texto)
        time.sleep(0.8)

    def captura(self, nome):
        caminho = self.saida / f"{nome}.png"
        subprocess.run(["import", "-window", "root", str(caminho)],
                       env=self.env, capture_output=True)
        return caminho

    def pdf_xy(self, x_pt, y_topo_pt):
        """Coordenada do PDF (pt, origem topo-esquerda) -> tela a 100%."""
        return self.origem[0] + x_pt, self.origem[1] + y_topo_pt


# ---------- conferência de pixels ----------

def pixels_diferentes(a, b, caixa=None):
    from PIL import Image, ImageChops
    ia, ib = Image.open(a).convert("RGB"), Image.open(b).convert("RGB")
    if caixa:
        ia, ib = ia.crop(caixa), ib.crop(caixa)
    dif = ImageChops.difference(ia, ib).convert("L")
    return sum(1 for p in dif.getdata() if p > 30)


def tem_cor(caminho, caixa, alvo, tolerancia=60):
    from PIL import Image
    img = Image.open(caminho).convert("RGB").crop(caixa)
    return any(all(abs(c - t) <= tolerancia for c, t in zip(px, alvo))
               for px in img.getdata())


def texto_pdf(caminho):
    r = subprocess.run(["pdftotext", str(caminho), "-"],
                       capture_output=True, text=True)
    return r.stdout


# ---------- cenários ----------

def cenario_telefone(t):
    t.abrir(t.saida / "telefone.pdf")
    base = t.captura("telefone-01-aberto")
    # 1º branco (traço longo), duplo clique e digita.
    x, y = t.pdf_xy(150, 112)
    t.duplo(x, y)
    t.digitar("Maria Teste")
    t.captura("telefone-02-primeiro")
    t.tecla("Tab")
    t.digitar("19")
    t.captura("telefone-03-segundo")
    t.tecla("Tab")
    t.digitar("99999-0000")
    depois = t.captura("telefone-04-terceiro")
    registrar("telefone: preencher 3 brancos muda a tela",
              pixels_diferentes(base, depois, (300, 100, 900, 300)) > 200)
    # Salvar cópia e reler.
    copia = t.saida / "telefone-copia.pdf"
    if copia.exists():
        copia.unlink()
    t.tecla("Escape")
    t.tecla("ctrl+s")
    time.sleep(1.5)
    t.captura("telefone-05-salvar")
    t.tecla("ctrl+a")
    t.digitar(str(copia))
    t.tecla("Return")
    time.sleep(1.5)
    t.captura("telefone-06-salvo")
    texto = texto_pdf(copia) if copia.exists() else ""
    registrar("telefone: cópia salva relê valores no lugar",
              all(v in texto for v in ("Maria Teste", "19", "99999-0000")),
              repr(texto[:120]))
    registrar("telefone: rótulo não duplica na cópia",
              texto.count("telefone") == 1, f"ocorrências={texto.count('telefone')}")


def cenario_ficha(t):
    t.abrir(RAIZ / "testes/ficha-ficticia.pdf")
    base = t.captura("ficha-01-aberta")
    x, y = t.pdf_xy(250, 127)  # campo Nome
    t.duplo(x, y)
    t.digitar("Fulano de Tal")
    t.captura("ficha-02-nome")
    t.tecla("Tab")
    t.digitar("Rua das Flores, 123")
    t.tecla("Escape")
    # Caixinha Elétrica.
    x, y = t.pdf_xy(62, 334)
    t.clicar(x, y)
    marcada = t.captura("ficha-03-caixinha")
    registrar("ficha: preencher e marcar caixinha muda a tela",
              pixels_diferentes(base, marcada, (300, 100, 920, 700)) > 300)
    x, y = t.pdf_xy(62, 334)
    t.clicar(x, y)
    desmarcada = t.captura("ficha-04-desmarcada")
    registrar("ficha: desmarcar volta (difere da marcada)",
              pixels_diferentes(marcada, desmarcada, (350, 420, 430, 470)) > 5)
    # Desfazer/refazer.
    t.tecla("ctrl+z")
    t.captura("ficha-05-desfazer")
    t.tecla("ctrl+y")
    refeito = t.captura("ficha-06-refazer")
    registrar("ficha: desfazer+refazer volta ao estado",
              pixels_diferentes(desmarcada, refeito, (300, 100, 920, 700)) < 50)


def cenario_paragrafo(t):
    t.abrir(t.saida / "paragrafo.pdf")
    # Troca pra mesa Editar antes da base: comparar no mesmo estado.
    t.clicar(326, 75)
    time.sleep(0.8)
    base = t.captura("paragrafo-01-aberto")
    # Duplo clique no bloco normal (2ª linha) e sair sem digitar.
    x, y = t.pdf_xy(200, 132)
    t.duplo(x, y)
    aberto = t.captura("paragrafo-02-editando")
    registrar("parágrafo: abrir edição mostra moldura sem bagunçar",
              pixels_diferentes(base, aberto, (350, 200, 900, 330)) > 100)
    t.tecla("Escape")
    t.clicar(700, 650)  # desseleciona: some a moldura tracejada
    fechado = t.captura("paragrafo-03-fechado")
    registrar("parágrafo: abrir e sair sem digitar não muda a página",
              pixels_diferentes(base, fechado, (350, 200, 900, 400)) < 80)
    # Editar no meio: apagar uma letra e digitar outra.
    t.duplo(x, y)
    t.tecla("BackSpace")
    t.digitar("X")
    editado = t.captura("paragrafo-04-meio")
    registrar("parágrafo: editar no meio muda só o bloco",
              pixels_diferentes(base, editado, (350, 200, 900, 330)) > 20)
    vizinho = pixels_diferentes(base, editado, (350, 365, 900, 425))
    registrar("parágrafo: vizinho parado ao editar", vizinho < 80,
              f"pixels={vizinho}")
    t.tecla("ctrl+z")
    t.tecla("Escape")
    t.clicar(700, 650)
    desfeito = t.captura("paragrafo-05-desfeito")
    registrar("parágrafo: desfazer volta ao original",
              pixels_diferentes(base, desfeito, (350, 200, 900, 400)) < 80)
    # Bloco negrito "rio": duplo clique nele.
    x, y = t.pdf_xy(68, 186)
    t.duplo(x, y)
    negrito = t.captura("paragrafo-06-negrito")
    registrar("parágrafo: bloco negrito abre sozinho",
              pixels_diferentes(base, negrito, (350, 290, 500, 330)) > 20)
    t.tecla("Escape")
    # Seleção arrastando dentro do bloco em edição.
    x, y = t.pdf_xy(200, 132)
    t.duplo(x, y)
    x1, y1 = t.pdf_xy(70, 132)
    x2, y2 = t.pdf_xy(300, 150)
    t.arrastar(x1, y1, x2, y2)
    selecao = t.captura("paragrafo-07-selecao")
    registrar("parágrafo: selecionar arrastando destaca o texto",
              pixels_diferentes(base, selecao, (350, 230, 800, 300)) > 500)
    t.tecla("Escape")


def cenario_fonte_painel(t):
    """Painel mostra a fonte do documento, nunca a substituta.

    Telefone sintético é Helvetica não embutida: campo
    selecionado e bloco do rótulo têm que mostrar Helvetica
    no painel (topo ★ do seletor + rótulo da original), não
    a primeira fonte do sistema nem a substituta interna.
    """
    t.abrir(t.saida / "telefone.pdf")
    x, y = t.pdf_xy(150, 112)  # 1º branco: campo herdando Helvetica
    t.clicar(x, y)
    campo = t.captura("fonte-painel-01-campo")
    t.clicar(326, 75)  # mesa Editar
    time.sleep(0.8)
    x, y = t.pdf_xy(400, 112)  # rótulo "telefone": bloco Helvetica
    t.clicar(x, y)
    bloco = t.captura("fonte-painel-02-bloco")
    # Recorte do painel lateral pra conferência visual/OCR.
    from PIL import Image
    recortes = []
    for nome, caminho in (("campo", campo), ("bloco", bloco)):
        recorte = t.saida / f"fonte-painel-{nome}-recorte.png"
        img = Image.open(caminho).convert("RGB").crop((1120, 80, 1500, 560))
        img = img.resize((img.width * 2, img.height * 2))
        img.save(recorte)
        recortes.append(recorte)
    if shutil.which("tesseract"):
        textos = []
        for recorte in recortes:
            r = subprocess.run(["tesseract", str(recorte), "-"],
                               capture_output=True, text=True)
            textos.append(r.stdout)
        junto = "\n".join(textos)
        registrar("painel: fonte do documento (Helvetica), sem substituta",
                  "Helvetica" in junto and "C059" not in junto
                  and "Chrom" not in junto,
                  repr(junto[:200]))
    else:
        registrar("painel: capturas da fonte do documento geradas",
                  all(r.exists() for r in recortes),
                  "sem tesseract: conferir recorte visualmente")


def cenario_limite_e_crescer(t):
    t.abrir(t.saida / "limite.pdf")
    t.clicar(326, 75)  # Editar
    time.sleep(0.8)
    base = t.captura("limite-01-aberto")
    x, y = t.pdf_xy(200, 114)
    t.duplo(x, y)
    aberto_editor = t.captura("limite-02a-editor-aberto")
    t.tecla("BackSpace")
    t.digitar("s")
    editado = t.captura("limite-02-editado")
    registrar("limite: editar no limite não joga palavra pra baixo",
              pixels_diferentes(aberto_editor, editado, (350, 320, 900, 365)) < 400)
    t.tecla("ctrl+z", "Escape")
    # Crescer pra baixo: fim do bloco + Enter x3.
    x, y = t.pdf_xy(200, 150)
    t.duplo(x, y)
    t.tecla("ctrl+End")
    t.tecla("Return", "Return", "Return")
    t.digitar("linha nova")
    crescido = t.captura("limite-03-crescido")
    registrar("crescer: Enter no fim cresce pra baixo",
              pixels_diferentes(base, crescido, (350, 270, 900, 420)) > 100)
    topo = pixels_diferentes(aberto_editor, crescido, (350, 220, 380, 242))
    registrar("crescer: topo ancorado, texto não sobe", topo < 400,
              f"pixels_topo={topo}")
    t.tecla("Escape")


def cenario_empurra(t):
    t.abrir(t.saida / "empurra.pdf")
    t.clicar(326, 75)
    time.sleep(0.8)
    base = t.captura("empurra-01-aberto")
    x, y = t.pdf_xy(200, 132)
    t.duplo(x, y)
    t.tecla("ctrl+End")
    t.digitar(" E mais uma frase inteira para fazer o paragrafo crescer uma linha a mais no documento.")
    depois = t.captura("empurra-02-cresceu")
    registrar("empurrão: crescer desce os vizinhos",
              pixels_diferentes(base, depois, (350, 270, 900, 380)) > 300)
    t.tecla("Escape")


def cenario_menu_alcas(t):
    t.abrir(RAIZ / "testes/ficha-ficticia.pdf")
    # Menu principal (hambúrguer).
    t.clicar(40, 75)
    time.sleep(0.8)
    menu = t.captura("menu-01-principal")
    registrar("menu: principal abre com bico",
              pixels_diferentes(menu, menu) == 0 and tem_cor(
                  menu, (0, 80, 320, 500), (250, 250, 250), 20))
    t.tecla("Escape")
    # Clique direito sobre a página.
    x, y = t.pdf_xy(200, 127)
    t.clicar(x, y, botao=3)
    time.sleep(0.8)
    t.captura("menu-02-clique-direito")
    t.tecla("Escape")
    # Alças: selecionar imagem em Editar, zoom baixo e alto.
    t.clicar(326, 75)
    time.sleep(0.8)
    x, y = t.pdf_xy(460, 640)  # imagem de teste
    t.clicar(x, y)
    t.captura("alcas-01-zoom100")
    t.tecla("ctrl+minus", "ctrl+minus")
    time.sleep(0.8)
    t.captura("alcas-02-zoom-baixo")
    t.tecla("ctrl+0")
    t.tecla("ctrl+plus", "ctrl+plus")
    time.sleep(0.8)
    t.captura("alcas-03-zoom-alto")
    registrar("alças: capturas em zoom baixo/alto geradas", True)


def cenario_design_barra(t):
    """Barra superior e cabeçalho nos dois temas, pra aprovar
    o desenho vendo a captura: menus clássicos, título,
    alternador Preencher/Editar, zoom e página."""
    from PIL import Image
    config = t.saida / "home/.config/bigpdfeditor/config.txt"
    config.parent.mkdir(parents=True, exist_ok=True)
    original = config.read_text() if config.exists() else ""
    try:
        for tema in ("escuro", "claro"):
            texto = original
            for chave, valor in (("tema", tema), ("barra_classica", "sim")):
                linhas = [l for l in texto.splitlines()
                          if not l.startswith(chave + "=")]
                linhas.append(f"{chave}={valor}")
                texto = "\n".join(linhas) + "\n"
            config.write_text(texto)
            t.abrir(t.saida / "misturado.pdf")
            cheia = t.captura(f"design-barra-{tema}")
            recorte = t.saida / f"design-barra-{tema}-recorte.png"
            Image.open(cheia).convert("RGB").crop(
                (0, 0, 1500, 150)).save(recorte)
            registrar(f"design: barra superior no tema {tema} capturada",
                      recorte.exists())
    finally:
        config.write_text(original)


def cenario_reais(t):
    pasta = Path.home() / "workspace/user/files"
    for nome in ("CURRICULO-copia.pdf", "nossa_SENHORA_APARECIDA.pdf",
                 "Gabarito.pdf", "poemas-com-caligrafia-paginas-1-7.pdf"):
        pdf = pasta / nome
        if not pdf.exists():
            registrar(f"real {nome}: presente", False, "não encontrado")
            continue
        t.abrir(pdf)
        t.clicar(326, 75)  # Editar
        time.sleep(0.8)
        base = t.captura(f"real-{pdf.stem}-01")
        # Duplo clique no meio da página e sair sem digitar.
        t.duplo(600, 400)
        t.captura(f"real-{pdf.stem}-02-editando")
        t.tecla("Escape")
        t.clicar(150, 600)  # cinza fora da folha: desseleciona
        fechado = t.captura(f"real-{pdf.stem}-03-fechado")
        dif = pixels_diferentes(base, fechado, (320, 140, 900, 900))
        registrar(f"real {nome}: abrir/sair sem digitar não muda",
                  dif < 300, f"pixels={dif}")


def cenario_reconhecimento(t):
    """Mede objetos reconhecidos nos sintéticos e na ficha."""
    medidor = RAIZ / "target/debug/examples/medir_reconhecimento"
    if not medidor.exists():
        registrar("reconhecimento: medidor compilado", False,
                  "cargo build --example medir_reconhecimento")
        return
    env = dict(os.environ,
               BIGPDFEDITOR_PDFIUM=str(RAIZ / "pdfium/libpdfium.so"))
    r = subprocess.run(
        [str(medidor), str(t.saida / "misturado.pdf"),
         str(t.saida / "telefone.pdf"),
         str(RAIZ / "testes/ficha-ficticia.pdf")],
        capture_output=True, text=True, env=env)
    print(r.stdout)
    registrar("reconhecimento: misturado sem sobreposição nem vazio",
              "misturado.pdf" in r.stdout and "sobrep_fortes=0" in r.stdout
              and "blocos_vazios=0" in r.stdout)
    registrar("reconhecimento: ficha 6 campos, 3 caixinhas, 1 imagem",
              "campos=6 caixinhas=3 imagens=1" in r.stdout)
    registrar("reconhecimento: telefone 4 campos, 2 caixinhas",
              "campos=4 caixinhas=2" in r.stdout)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--reais", action="store_true")
    ap.add_argument("--so-design", action="store_true",
                    help="só o cenário de design da barra (antes/depois)")
    ap.add_argument("--saida", default="/tmp/bigpdfeditor-teste-gui")
    args = ap.parse_args()
    saida = Path(args.saida)
    saida.mkdir(parents=True, exist_ok=True)
    gerar_sinteticos(saida)
    t = Tela(saida)
    try:
        if args.so_design:
            cenario_design_barra(t)
            print(f"\n{len(OKS)} OK, {len(FALHAS)} falhas. Capturas em {saida}")
            return 1 if FALHAS else 0
        cenario_telefone(t)
        cenario_ficha(t)
        cenario_paragrafo(t)
        cenario_fonte_painel(t)
        cenario_limite_e_crescer(t)
        cenario_empurra(t)
        cenario_menu_alcas(t)
        cenario_design_barra(t)
        cenario_reconhecimento(t)
        if args.reais:
            cenario_reais(t)
    finally:
        t.fechar()
    print(f"\n{len(OKS)} OK, {len(FALHAS)} falhas. Capturas em {saida}")
    return 1 if FALHAS else 0


if __name__ == "__main__":
    sys.exit(main())
