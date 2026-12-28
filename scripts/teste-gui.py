#!/usr/bin/env python3
"""Arnês de teste da GUI real do BigPDFEditor (consolidação).

Abre o programa numa tela virtual (Xvfb), clica, digita, seleciona,
preenche, salva cópia e captura a tela em cada cenário, conferindo
pixels e o texto da cópia salva. É a lista fechada que roda inteira
antes de qualquer subida — defeito achado aqui se corrige e a lista
roda de novo inteira, não só o cenário que falhou.

Uso:
    python3 scripts/teste-gui.py [--reais] [--saida DIR]

--reais inclui os PDFs reais locais em ~/workspace/user/files/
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
    # Declaração: rótulo curto sem dois-pontos antes do branco.
    pdf_sintetico(pasta / "declaracao.pdf", [
        (60, 100, "F2", 14, "Declaracao ficticia", 0),
        (60, 140, "F1", 12, "Eu, ____________________________, declaro que li o documento.", 0),
        (60, 190, "F1", 12, "Assinatura: ____________________", 0),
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
    # Justificado encostado nas duas margens, negrito no fim
    # da 1a linha, ultima palavra exatamente na margem.
    pdf_sintetico(pasta / "margem.pdf", [
        (60, 120, "F1", 12, "Texto justificado que encosta nas duas margens da folha e", 3.4),
        (60, 138, "F1", 12, "continua na segunda linha tambem cheia ate a margem com", 3.2),
        (60, 156, "F1", 12, "terceira linha do paragrafo para conferir a abertura dele.", 2.8),
        (60, 200, "F1", 12, "Linha com palavra final em", 0),
        (232, 200, "F2", 12, "negrito", 0),
        (60, 218, "F1", 12, "e a continuacao dela na linha seguinte do bloco vizinho.", 0),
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
    # Bloco de uma palavra entre linhas vizinhas próximas
    # (foto registrada: caixa de edição cobrindo cima e baixo).
    pdf_sintetico(pasta / "vizinhos.pdf", [
        (60, 120, "F1", 12, "Comunidade ficticia de acolhimento e cuidado", 0),
        (60, 137, "F1", 12, "Palavra", 0),
        (118, 137, "F2", 12, "Cana", 0),
        (152, 137, "F1", 12, "no meio da linha do documento", 0),
        (60, 154, "F1", 12, "Linha de baixo bem perto da linha do meio", 0),
    ])
    # Sujeira: letra solta afastada no fim da linha, e
    # palavra curta legitima colada na linha.
    pdf_sintetico(pasta / "sujeira.pdf", [
        (60, 120, "F1", 12, "Texto da linha com palavra curta a seguir", 0),
        (60, 138, "F1", 12, "e a continuacao dela bem colada aqui", 0),
        (520, 120, "F1", 12, "e", 0),
    ])
    # Título small caps de mentira: "A" grande, "ULA" menor,
    # número curto — vídeo registrado na Aula 29.
    pdf_sintetico(pasta / "titulo.pdf", [
        (240, 120, "F2", 20, "A", 0),
        (255, 120, "F2", 14, "ULA", 0),
        (292, 120, "F2", 20, "29", 0),
        (200, 210, "F2", 16, "Subtitulo do documento", 0),
    ])
    # Chave de estilo (tipo, tamanho, cor, peso, case):
    # caixa alta e sigla com bloco próprio, número fora do
    # título small caps.
    pdf_sintetico(pasta / "chave.pdf", [
        (60, 100, "F1", 12, "casa", 0),
        (95, 100, "F1", 12, "GRANDE", 0),
        (150, 100, "F1", 12, "casa", 0),
        (60, 140, "F2", 20, "A", 0),
        (75, 140, "F2", 14, "ULA", 0),
        (112, 140, "F2", 20, "29", 0),
        (60, 190, "F1", 12, "a", 0),
        (75, 190, "F1", 12, "ONU", 0),
        (115, 190, "F1", 12, "anunciou", 0),
    ])
    # Painel de caixa: bloco maiúsculo e bloco minúsculo.
    pdf_sintetico(pasta / "painel-caixa.pdf", [
        (60, 120, "F2", 16, "MAIUSCULO", 0),
        (60, 170, "F1", 16, "minusculo", 0),
    ])
    # Título de UMA linha centrado (foto registrada): ao
    # digitar e quebrar pra segunda, a primeira fica
    # imóvel e o bloco cresce só pra baixo.
    pdf_sintetico(pasta / "titulo-uma-linha.pdf", [
        (82, 120, "F2", 16, "Termo de Admissao e Consentimento de Acolhimento", 0),
        (60, 200, "F1", 12, "Texto vizinho abaixo do titulo, parado.", 0),
    ])
    # Título maiúsculo grande centrado (foto registrada:
    # "CURRICULO SIM" cortado pela moldura, "A" abaixo).
    pdf_sintetico(pasta / "titulo-maiusculo.pdf", [
        (238, 63, "F2", 20, "CURRÍCULO", 0),
        (86, 150, "F1", 12, "Texto vizinho abaixo do titulo.", 0),
    ])
    # Borda na primeira letra (foto registrada): linha cheia
    # perto da margem, espaço + uma letra.
    pdf_sintetico(pasta / "borda.pdf", [
        (60, 120, "F1", 12, "Quem procura com calma, abra os olhos com atencao.", 0),
        (60, 170, "F1", 12, "Linha vizinha abaixo, parada.", 0),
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

def preparar_schemas(saida):
    """Garante o schema do diálogo de arquivo do GTK4.

    Sem `org.gtk.gtk4.Settings.FileChooser` instalado, o
    GtkFileDialog aborta o programa inteiro ao abrir (foi o
    que derrubou salvar cópia neste ambiente: tela preta e
    nenhum arquivo). Se o schema já existe no sistema, não
    mexe em nada. Se só existe o XML solto (sysroot de
    simulação), compila uma cópia na pasta de saída e aponta
    GSETTINGS_SCHEMA_DIR pra ela.
    """
    if os.environ.get("GSETTINGS_SCHEMA_DIR"):
        return {}
    try:
        r = subprocess.run(["gsettings", "list-schemas"],
                           capture_output=True, text=True, timeout=10)
        if "org.gtk.gtk4.Settings.FileChooser" in r.stdout:
            return {}
    except (OSError, subprocess.TimeoutExpired):
        pass
    candidatos = [
        Path("/usr/share/glib-2.0/schemas"),
        Path("/usr/local/share/glib-2.0/schemas"),
        Path.home() / ".cache/bigpdfview-sim/sysroot/usr/share/glib-2.0/schemas",
    ]
    for pasta in candidatos:
        xml = pasta / "org.gtk.gtk4.Settings.FileChooser.gschema.xml"
        if not xml.exists():
            continue
        destino = saida / "schemas"
        destino.mkdir(parents=True, exist_ok=True)
        for arquivo in pasta.iterdir():
            if arquivo.suffix in (".xml", ".override"):
                shutil.copy(arquivo, destino / arquivo.name)
        r = subprocess.run(["glib-compile-schemas", str(destino)],
                           capture_output=True, text=True)
        if r.returncode == 0 and (destino / "gschemas.compiled").exists():
            return {"GSETTINGS_SCHEMA_DIR": str(destino)}
    return {}


class Tela:
    def __init__(self, saida, display=None):
        # Display configurável: outra tela virtual ocupando
        # o :99 fazia captura/clique caírem na tela errada.
        display = display or os.environ.get("BIGPDFEDITOR_DISPLAY", ":99")
        self.saida = saida
        self.display = display
        self.env = dict(os.environ, DISPLAY=display)
        self.xvfb = subprocess.Popen(
            ["Xvfb", display, "-screen", "0", "1600x1000x24"],
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        time.sleep(1)
        self.app = None
        self.origem = (312, 130)  # página A4 a 100% na janela 1500x950
        self.env_app = preparar_schemas(saida)
        # Sem dbus/dconf na tela virtual: settings em memória
        # evita o diálogo de arquivo tentar gravar no dconf.
        self.env_app.setdefault("GSETTINGS_BACKEND", "memory")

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
                   BIGPDFEDITOR_PDFIUM=str(RAIZ / "pdfium/libpdfium.so"),
                   **self.env_app)
        binario = os.environ.get(
            "BIGPDFEDITOR_BIN", str(RAIZ / "target/debug/bigpdfeditor"))
        # stderr em log: crash do app não pode virar só
        # "arquivo não criado" sem causa registrada.
        log = open(self.saida / "app.log", "ab")
        self.app = subprocess.Popen([binario, str(pdf)], env=env,
                                    stdout=log, stderr=log)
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

    def arrastar_capturando(self, x1, y1, x2, y2, nome):
        """Arrasta e captura com o botão ainda apertado (guias
        de encaixe só existem durante o arrasto)."""
        self.xdo("mousemove", str(int(x1)), str(int(y1)))
        time.sleep(0.25)
        self.xdo("mousedown", "1")
        for i in range(1, 11):
            self.xdo("mousemove", str(int(x1 + (x2 - x1) * i / 10)),
                     str(int(y1 + (y2 - y1) * i / 10)))
            time.sleep(0.06)
        time.sleep(0.4)
        caminho = self.captura(nome)
        self.xdo("mouseup", "1")
        time.sleep(0.6)
        return caminho

    def tecla(self, *teclas):
        for t in teclas:
            self.xdo("key", t)
            time.sleep(0.3)

    def digitar(self, texto):
        self.xdo("type", "--delay", "25", texto)
        time.sleep(0.8)

    def captura(self, nome):
        caminho = self.saida / f"{nome}.png"
        r = subprocess.run(["import", "-window", "root", str(caminho)],
                           env=self.env, capture_output=True, text=True)
        if r.returncode != 0 or not caminho.exists():
            raise RuntimeError(
                f"captura {nome} falhou: {r.stderr.strip()}")
        return caminho

    def pdf_xy(self, x_pt, y_topo_pt):
        """Coordenada do PDF (pt, origem topo-esquerda) -> tela a 100%."""
        return self.origem[0] + x_pt, self.origem[1] + y_topo_pt

    def salvar_copia(self, copia, captura_dialogo=None):
        """Ctrl+S, digita o caminho no diálogo e espera o
        arquivo existir (até 10s), em vez de dormir um tempo
        fixo e conferir no escuro."""
        if copia.exists():
            copia.unlink()
        self.tecla("Escape")
        self.tecla("ctrl+s")
        time.sleep(1.5)
        if captura_dialogo:
            self.captura(captura_dialogo)
        self.tecla("ctrl+a")
        self.digitar(str(copia))
        self.tecla("Return")
        for _ in range(40):
            if copia.exists() and copia.stat().st_size > 0:
                break
            if self.app and self.app.poll() is not None:
                break
            time.sleep(0.25)
        time.sleep(0.5)
        return copia.exists()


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


def pixels_rosa(caminho, caixa):
    """Pixels da guia de encaixe (rosa) dentro da caixa."""
    from PIL import Image
    img = Image.open(caminho).convert("RGB").crop(caixa)
    return sum(1 for r, g, b in img.getdata()
               if r > 200 and g < 210 and b > 150 and r - g > 40)


def bbox_tinta(caminho, caixa):
    """Caixa da tinta escura (largura, altura) no recorte."""
    from PIL import Image
    img = Image.open(caminho).convert("RGB").crop(caixa)
    pts = [(x, y) for y in range(img.height) for x in range(img.width)
           if sum(img.getpixel((x, y))) < 300]
    if not pts:
        return (0, 0)
    xs = [p[0] for p in pts]
    ys = [p[1] for p in pts]
    return (max(xs) - min(xs) + 1, max(ys) - min(ys) + 1)


def tinta_diferente(a, b, caixa):
    """Pixels de tinta (escuros) que mudaram de lugar."""
    from PIL import Image
    ia = Image.open(a).convert("RGB").crop(caixa)
    ib = Image.open(b).convert("RGB").crop(caixa)
    dif = 0
    for y in range(ia.height):
        for x in range(ia.width):
            ta = sum(ia.getpixel((x, y))) < 300
            tb = sum(ib.getpixel((x, y))) < 300
            if ta != tb:
                dif += 1
    return dif


def bandas_tinta(caminho, caixa):
    """Faixas horizontais de tinta (topo, x0, x1) no recorte:
    uma por linha de texto, pra comparar quebra e posição
    entre editando e fora sem exigir pixel igual de motores
    de fonte diferentes (Pango x Cairo)."""
    from PIL import Image
    img = Image.open(caminho).convert("RGB").crop(caixa)
    linhas = {}
    for y in range(img.height):
        xs = [x for x in range(img.width)
              if sum(img.getpixel((x, y))) < 300]
        if xs:
            linhas[y] = (min(xs), max(xs))
    bandas = []
    for y in sorted(linhas):
        if bandas and y - bandas[-1][1] <= 2:
            topo, _, x0, x1 = bandas[-1]
            bandas[-1] = (topo, y, min(x0, linhas[y][0]),
                          max(x1, linhas[y][1]))
        else:
            bandas.append((y, y, linhas[y][0], linhas[y][1]))
    return [(topo, x0, x1) for topo, _, x0, x1 in bandas]


def bbox_cor(caminho, caixa, alvo, tolerancia=70):
    """Caixa (x0, y0, x1, y1) dos pixels perto da cor alvo."""
    from PIL import Image
    img = Image.open(caminho).convert("RGB").crop(caixa)
    pts = [(x, y) for y in range(img.height) for x in range(img.width)
           if all(abs(c - t) <= tolerancia
                  for c, t in zip(img.getpixel((x, y)), alvo))]
    if not pts:
        return None
    xs = [p[0] for p in pts]
    ys = [p[1] for p in pts]
    return (min(xs), min(ys), max(xs), max(ys))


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
    t.salvar_copia(copia, "telefone-05-salvar")
    t.captura("telefone-06-salvo")
    texto = texto_pdf(copia) if copia.exists() else ""
    registrar("telefone: cópia salva relê valores no lugar",
              all(v in texto for v in ("Maria Teste", "19", "99999-0000")),
              repr(texto[:120]))
    registrar("telefone: rótulo não duplica na cópia",
              texto.count("telefone") == 1, f"ocorrências={texto.count('telefone')}")


def cenario_declaracao(t):
    """Foto registrada: "Eu, ____," abria já com "Eu," copiado
    dentro da caixa. Campo vazio abre vazio."""
    t.abrir(t.saida / "declaracao.pdf")
    base = t.captura("declaracao-01-aberta")
    x, y = t.pdf_xy(180, 132)  # branco depois do "Eu,"
    t.duplo(x, y)
    t.xdo("mousemove", "700", "650")  # ponteiro fora do recorte
    time.sleep(0.3)
    aberta = t.captura("declaracao-02-editando")
    # Interior do branco (sem a borda azul): sem texto
    # copiado, nenhum pixel escuro de letra dentro da caixa.
    from PIL import Image
    img = Image.open(aberta).convert("RGB").crop(
        (t.origem[0] + 100, t.origem[1] + 121,
         t.origem[0] + 260, t.origem[1] + 130))
    escuros = sum(1 for px in img.getdata() if sum(px) < 240)
    registrar("declaracao: entrar na edicao nao copia o rotulo",
              escuros < 10, f"escuros={escuros}")
    t.digitar("Maria Teste")
    t.captura("declaracao-03-preenchida")
    copia = t.saida / "declaracao-copia.pdf"
    t.salvar_copia(copia)
    t.captura("declaracao-04-salva")
    texto = texto_pdf(copia) if copia.exists() else ""
    registrar("declaracao: copia salva sem duplicar o Eu",
              texto.count("Eu") == 1 and "Maria Teste" in texto,
              repr(texto[:160]))


def caixa_laranja(caminho):
    """Retângulo (x0,y0,x1,y1) dos pixels da moldura laranja."""
    from PIL import Image
    img = Image.open(caminho).convert("RGB")
    xs, ys = [], []
    for y in range(img.height):
        for x in range(img.width):
            r, g, b = img.getpixel((x, y))
            if r > 180 and 70 < g < 170 and b < 90:
                xs.append(x)
                ys.append(y)
    if not xs:
        return None
    return min(xs), min(ys), max(xs), max(ys)


def cenario_vizinhos(t):
    """Foto registrada ("surreal"): bloco em edição com a caixa
    maior/deslocada, cobrindo a linha de cima e a de baixo."""
    t.abrir(t.saida / "vizinhos.pdf")
    t.clicar(326, 75)  # mesa Editar
    time.sleep(0.8)
    base = t.captura("vizinhos-01-aberto")
    x, y = t.pdf_xy(132, 130)  # "Cana" em negrito, linha do meio
    t.duplo(x, y)
    editando = t.captura("vizinhos-02-editando")
    caixa = caixa_laranja(editando)
    altura = (caixa[3] - caixa[1]) if caixa else 999
    registrar("vizinhos: moldura abraca o bloco sem cobrir vizinhos",
              caixa is not None and altura <= 30,
              f"caixa={caixa} altura={altura}")
    # Linhas de cima e de baixo intactas fora da moldura.
    cima = (t.origem[0] + 55, t.origem[1] + 100,
            t.origem[0] + 420, t.origem[1] + 118)
    baixo = (t.origem[0] + 55, t.origem[1] + 142,
             t.origem[0] + 420, t.origem[1] + 160)
    registrar("vizinhos: linha de cima visivel e intacta",
              pixels_diferentes(base, editando, cima) < 80,
              f"pixels={pixels_diferentes(base, editando, cima)}")
    registrar("vizinhos: linha de baixo visivel e intacta",
              pixels_diferentes(base, editando, baixo) < 80,
              f"pixels={pixels_diferentes(base, editando, baixo)}")
    t.tecla("Escape")
    t.clicar(700, 650)  # desseleciona: some a moldura solida
    fora = t.captura("vizinhos-03-fora")
    registrar("vizinhos: sair sem digitar nao muda a pagina",
              pixels_diferentes(base, fora, (350, 220, 900, 330)) < 80,
              f"pixels={pixels_diferentes(base, fora, (350, 220, 900, 330))}")


def cenario_estica_suave(t):
    """Referencia registrada (Word-sys): conforme digita, o
    bloco estica suave, sem salto nem tremida por tecla."""
    t.abrir(t.saida / "empurra.pdf")
    t.clicar(326, 75)  # mesa Editar
    time.sleep(0.8)
    x, y = t.pdf_xy(200, 128)  # primeiro paragrafo
    t.duplo(x, y)
    t.tecla("End")
    alturas = []
    larguras = []
    for i, pedaco in enumerate([
            " e continua crescendo", " com mais palavras aqui",
            " para ganhar outra linha", " e mais uma linha inteira",
            " sem pular nem tremer nada"]):
        t.digitar(pedaco)
        cap = t.captura(f"estica-{i+1:02d}")
        caixa = caixa_laranja(cap)
        if caixa:
            larguras.append(caixa[2] - caixa[0])
            alturas.append(caixa[3] - caixa[1])
    t.captura("estica-final")
    saltos = [b - a for a, b in zip(alturas, alturas[1:])]
    registrar("estica: altura cresce sem salto nem tremida",
              len(alturas) == 5 and all(-2 <= s <= 24 for s in saltos)
              and alturas[-1] > alturas[0],
              f"alturas={alturas} saltos={saltos}")
    registrar("estica: largura estavel enquanto digita",
              len(larguras) == 5
              and max(larguras) - min(larguras) <= 6,
              f"larguras={larguras}")
    t.tecla("Escape")


def cenario_margem(t):
    """Relato: texto na margem bagunca ao editar. Variacoes:
    justificado nas duas margens, edicao no meio e no fim,
    zoom acima e abaixo de 100%."""
    t.abrir(t.saida / "margem.pdf")
    t.clicar(326, 75)  # mesa Editar
    time.sleep(0.8)
    base = t.captura("margem-01-aberto")
    x, y = t.pdf_xy(250, 132)  # meio do paragrafo justificado
    t.duplo(x, y)
    aberto = t.captura("margem-02-editando")
    caixa = caixa_laranja(aberto)
    altura = (caixa[3] - caixa[1]) if caixa else 999
    registrar("margem: justificado abre sem requebrar (3 linhas)",
              caixa is not None and altura <= 62,
              f"caixa={caixa} altura={altura}")
    # A 3a linha original nao pode sobrar fora da moldura
    # (era o sintoma: "com" caia e a 3a linha vazava embaixo).
    from PIL import Image
    abaixo = Image.open(aberto).convert("RGB").crop(
        (t.origem[0] + 55, t.origem[1] + 158,
         t.origem[0] + 420, t.origem[1] + 172))
    escuros = sum(1 for px in abaixo.getdata() if sum(px) < 240)
    registrar("margem: terceira linha dentro da moldura",
              escuros < 30, f"escuros_abaixo={escuros}")
    t.tecla("BackSpace")
    t.digitar("s")
    meio = t.captura("margem-03-meio")
    caixa2 = caixa_laranja(meio)
    altura2 = (caixa2[3] - caixa2[1]) if caixa2 else 999
    registrar("margem: editar no meio nao bagunca o paragrafo",
              abs(altura2 - altura) <= 4,
              f"altura {altura} -> {altura2}")
    t.tecla("ctrl+End")
    t.digitar(" fim")
    fim = t.captura("margem-04-fim")
    caixa3 = caixa_laranja(fim)
    altura3 = (caixa3[3] - caixa3[1]) if caixa3 else 999
    registrar("margem: editar no fim cresce no maximo uma linha",
              altura3 - altura2 <= 22, f"altura {altura2} -> {altura3}")
    t.tecla("Escape")
    t.tecla("ctrl+z", "ctrl+z")
    t.clicar(700, 650)
    fora = t.captura("margem-05-fora")
    registrar("margem: desfazer volta a pagina original",
              pixels_diferentes(base, fora, (360, 230, 730, 300)) < 120,
              f"pixels={pixels_diferentes(base, fora, (360, 230, 730, 300))}")
    # Zoom alto e baixo: capturas pra conferir a abertura.
    for _ in range(6):
        t.tecla("ctrl+plus")
    time.sleep(0.8)
    t.captura("margem-06-zoom-alto")
    for _ in range(12):
        t.tecla("ctrl+minus")
    time.sleep(0.8)
    t.captura("margem-07-zoom-baixo")
    t.tecla("ctrl+0")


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
    # Caixinha Elétrica (centro do [ ], não o rótulo).
    # Ponteiro fora do recorte antes de capturar: a mãozinha
    # sobre a caixinha entrava na conta de pixels e a
    # comparação marcada/desmarcada/refeito oscilava.
    x, y = t.pdf_xy(58, 334)
    t.clicar(x, y)
    t.xdo("mousemove", "100", "650")
    time.sleep(0.4)
    marcada = t.captura("ficha-03-caixinha")
    registrar("ficha: preencher e marcar caixinha muda a tela",
              pixels_diferentes(base, marcada, (300, 100, 920, 700)) > 300)
    x, y = t.pdf_xy(58, 334)
    t.clicar(x, y)
    t.xdo("mousemove", "100", "650")
    time.sleep(0.4)
    desmarcada = t.captura("ficha-04-desmarcada")
    registrar("ficha: desmarcar volta (difere da marcada)",
              pixels_diferentes(marcada, desmarcada, (355, 445, 405, 485)) > 5,
              f"pixels={pixels_diferentes(marcada, desmarcada, (355, 445, 405, 485))}")
    # Desfazer/refazer.
    t.tecla("ctrl+z")
    t.captura("ficha-05-desfazer")
    t.tecla("ctrl+y")
    t.xdo("mousemove", "100", "650")
    time.sleep(0.4)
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
    t.clicar(700, 650)  # desseleciona: some a moldura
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
    # Espera o popover principal fechar de verdade: clique
    # direito chegando durante o fechamento era engolido
    # pra dispensar o menu e o menu direito não abria.
    time.sleep(1.0)
    t.xdo("mousemove", "700", "650")
    time.sleep(0.4)
    # Clique direito sobre a página: abre neutro, sem item
    # destacado/pressionado nem clique fantasma no último.
    x, y = t.pdf_xy(200, 127)
    t.clicar(x, y, botao=3)
    time.sleep(0.8)
    direito = t.captura("menu-02-clique-direito")
    from PIL import Image
    img = Image.open(direito).convert("RGB").crop((380, 280, 650, 460))
    destaque = sum(1 for r, g, b in img.getdata()
                   if b > 200 and r < 140 and 90 < g < 190)
    registrar("menu direito: abre neutro, sem item clicado",
              destaque < 30, f"pixels_destaque={destaque}")
    # Hover de verdade destaca; clique deliberado funciona
    # (fecha o menu).
    t.xdo("mousemove", "500", "342")
    time.sleep(0.6)
    hover = t.captura("menu-03-direito-hover")
    img = Image.open(hover).convert("RGB").crop((390, 325, 640, 360))
    fundo = sum(1 for r, g, b in img.getdata()
                if b > 220 and 160 < r < 230 and g > 190)
    registrar("menu direito: hover destaca ao mexer",
              fundo > 500, f"pixels_hover={fundo}")
    t.clicar(500, 303)
    time.sleep(0.6)
    fechado = t.captura("menu-04-direito-clicado")
    registrar("menu direito: clique deliberado fecha e age",
              pixels_diferentes(hover, fechado, (380, 280, 650, 460)) > 500)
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


def cenario_guias(t):
    """Relato: linhas de deslocamento transparentes, só as
    das margens e as centrais visíveis. Encaixe igual."""
    t.abrir(t.saida / "misturado.pdf")
    t.clicar(326, 75)  # Editar
    time.sleep(0.8)
    # Bloco "Valor" em pdf (220,280); arrasta a borda
    # esquerda dele até a margem (56,69pt): guia visível.
    gx, gy = t.pdf_xy(235, 275)
    t.clicar(gx, gy)
    tx, ty = t.pdf_xy(72, 275)
    margem = t.arrastar_capturando(gx, gy, tx, ty, "guias-01-margem")
    rosa = pixels_rosa(margem, (366, 180, 372, 800))
    registrar("guias: linha da margem visível ao encaixar",
              rosa > 100, f"pixels_rosa={rosa}")
    t.tecla("ctrl+z")
    time.sleep(0.5)
    # Arrasta o centro do bloco "Primeiro" (60,302) até o
    # centro da folha (297,5pt): linha central visível.
    gx, gy = t.pdf_xy(85, 297)
    t.clicar(gx, gy)
    tx, ty = t.pdf_xy(322, 297)
    centro = t.arrastar_capturando(gx, gy, tx, ty, "guias-02-centro")
    rosa = pixels_rosa(centro, (607, 180, 613, 800))
    registrar("guias: linha central visível ao encaixar",
              rosa > 100, f"pixels_rosa={rosa}")
    t.tecla("ctrl+z")
    time.sleep(0.5)
    # Arrasta até alinhar com o vizinho "Valor" (x=220pt),
    # ponto intermediário: encaixa, mas sem guia visível.
    t.clicar(gx, gy)
    tx, ty = t.pdf_xy(245, 297)
    meio = t.arrastar_capturando(gx, gy, tx, ty, "guias-03-intermediario")
    rosa = pixels_rosa(meio, (530, 180, 535, 800))
    registrar("guias: intermediária transparente, encaixe igual",
              rosa < 20, f"pixels_rosa={rosa}")
    t.tecla("ctrl+z")


def cenario_caixa_enter_encolhida(t):
    """Relato: opções de caixa na barra, Enter sem virar em
    pé e abrir edição sem encolher visível."""
    # Encolhida: tinta do parágrafo justificado antes e
    # depois de abrir a edição, largura quase igual.
    t.abrir(t.saida / "margem.pdf")
    t.clicar(326, 75)
    time.sleep(0.8)
    base = t.captura("encolhida-01-antes")
    x, y = t.pdf_xy(200, 132)
    t.duplo(x, y)
    aberto = t.captura("encolhida-02-editando")
    caixa = (372, 237, 760, 290)
    antes = bbox_tinta(base, caixa)
    depois = bbox_tinta(aberto, caixa)
    registrar("encolhida: abrir edição quase não encolhe",
              depois[0] >= antes[0] * 0.97,
              f"largura {antes[0]} -> {depois[0]}")
    t.tecla("Escape")
    # Caixa do texto: bloco "Primeiro" vira maiúsculas pelo
    # botão AA do painel, desfazer volta.
    t.abrir(t.saida / "misturado.pdf")
    t.clicar(326, 75)
    time.sleep(0.8)
    x, y = t.pdf_xy(85, 297)
    t.clicar(x, y)
    painel = t.captura("caixa-01-painel")
    # Botões AA aa Aa Aa na linha abaixo de negrito/itálico.
    t.clicar(1277, 486)
    time.sleep(0.8)
    maiusculas = t.captura("caixa-02-maiusculas")
    registrar("caixa: AA deixa o bloco em maiúsculas",
              pixels_diferentes(painel, maiusculas, (360, 415, 470, 445)) > 50)
    t.tecla("ctrl+z")
    time.sleep(0.5)
    desfeito = t.captura("caixa-03-desfeito")
    registrar("caixa: desfazer volta o texto",
              pixels_diferentes(maiusculas, desfeito, (360, 415, 470, 445)) > 50)
    # Enter em linha curta: linha nova horizontal, bloco
    # cresce pra baixo, nada em pé.
    t.abrir(t.saida / "vizinhos.pdf")
    t.clicar(326, 75)
    time.sleep(0.8)
    x, y = t.pdf_xy(130, 132)
    t.duplo(x, y)
    t.tecla("ctrl+End")
    t.tecla("Return")
    t.digitar("nova linha horizontal")
    enter = t.captura("enter-01-linha-nova")
    largura, altura = bbox_tinta(enter, (420, 250, 760, 320))
    registrar("enter: linha nova horizontal, sem virar em pé",
              largura > 120 and largura > altura * 2,
              f"tinta {largura}x{altura}")
    t.tecla("Escape")


def cenario_titulo(t):
    """Vídeo registrado: título small caps, segmento curto
    digitando sem espremer nem sobrepor vizinho."""
    t.abrir(t.saida / "titulo.pdf")
    t.clicar(326, 75)
    time.sleep(0.8)
    base = t.captura("titulo-01-aberto")
    # Segmento numérico "29": digita 9 repetido.
    x, y = t.pdf_xy(300, 114)
    t.duplo(x, y)
    t.tecla("ctrl+End")
    t.digitar("99999")
    depois = t.captura("titulo-02-numero")
    largura, altura = bbox_tinta(depois, (540, 225, 820, 265))
    registrar("titulo: numero curto estica sem espremer",
              largura > 90, f"tinta {largura}x{altura}")
    t.tecla("Escape")
    t.abrir(t.saida / "titulo.pdf")
    t.clicar(326, 75)
    time.sleep(0.8)
    # Primeira letra maior (APARECIDA): bloco próprio,
    # digitar nela não sobrepõe o vizinho em silêncio.
    x, y = t.pdf_xy(246, 114)
    t.duplo(x, y)
    time.sleep(0.5)
    t.tecla("ctrl+End")
    t.digitar("AAAAA")
    letra = t.captura("titulo-03-letra")
    largura, altura = bbox_tinta(letra, (540, 225, 860, 265))
    registrar("titulo: inicial maior com bloco proprio",
              largura > 60, f"titulo inteiro tinta {largura}x{altura}")
    t.tecla("Escape")


def cenario_borda_primeira_letra(t):
    """Relato: abrir edição, deixar espaço e digitar uma
    letra — a borda só esticava na segunda letra. Tem de
    acompanhar a primeira, na mesma tecla."""
    t.abrir(t.saida / "borda.pdf")
    t.clicar(326, 75)
    time.sleep(0.8)
    x, y = t.pdf_xy(200, 114)
    t.duplo(x, y)
    t.tecla("ctrl+End")
    antes = caixa_laranja(t.captura("borda-01-aberto"))
    t.tecla("space")
    t.xdo("key", "t")
    time.sleep(0.15)
    uma = caixa_laranja(t.captura("borda-02-uma-letra"))
    t.xdo("key", "e")
    time.sleep(0.15)
    duas = caixa_laranja(t.captura("borda-03-duas-letras"))
    largura = lambda c: (c[2] - c[0]) if c else 0
    altura = lambda c: (c[3] - c[1]) if c else 0
    registrar("borda: estica ja na primeira letra",
              largura(uma) > largura(antes) + 2
              or altura(uma) > altura(antes) + 4,
              f"antes={antes} uma={uma} duas={duas}")
    t.tecla("Escape")


def cenario_caixa_selecionada(t):
    """Opção de caixa vem selecionada conforme o bloco:
    maiúsculo acende AA, minúsculo acende aa."""
    t.abrir(t.saida / "painel-caixa.pdf")
    t.clicar(326, 75)
    time.sleep(0.8)
    x, y = t.pdf_xy(110, 114)
    t.clicar(x, y)
    time.sleep(0.5)
    maiusculo = t.captura("caixa-sel-01-maiusculo")
    x, y = t.pdf_xy(110, 164)
    t.clicar(x, y)
    time.sleep(0.5)
    minusculo = t.captura("caixa-sel-02-minusculo")
    # Linha dos botões AA aa Aa Aa no painel direito.
    faixa = (1230, 465, 1390, 510)
    registrar("caixa selecionada: painel muda com o bloco",
              pixels_diferentes(maiusculo, minusculo, faixa) > 100,
              f"pixels={pixels_diferentes(maiusculo, minusculo, faixa)}")
    # Recortes pra conferência visual do botão aceso.
    from PIL import Image
    for nome, caminho in (("maiusculo", maiusculo), ("minusculo", minusculo)):
        Image.open(caminho).crop(faixa).save(
            t.saida / f"caixa-sel-recorte-{nome}.png")
    t.tecla("Escape")


def cenario_titulo_uma_linha(t):
    """Foto registrada: título era uma linha só; digitando
    até quebrar, a primeira linha fica imóvel e o bloco
    cresce só pra baixo, sem cortar a primeira."""
    t.abrir(t.saida / "titulo-uma-linha.pdf")
    t.clicar(326, 75)
    time.sleep(0.8)
    base = t.captura("titulo1-01-antes")
    x, y = t.pdf_xy(300, 114)
    t.duplo(x, y)
    time.sleep(0.5)
    t.tecla("ctrl+End")
    time.sleep(0.3)
    aberto = t.captura("titulo1-02-editando")
    t.digitar("oooooooooooo")
    time.sleep(0.8)
    crescido = t.captura("titulo1-03-crescido")
    # Faixa da primeira linha na tela (título a 100%).
    ox, oy = t.origem
    faixa1 = (ox + 70, oy + 100, ox + 405, oy + 132)
    dif1 = tinta_diferente(aberto, crescido, faixa1)
    registrar("titulo 1 linha: primeira linha imovel ao quebrar",
              dif1 < 400, f"tinta primeira linha={dif1}")
    # Moldura laranja cresce pra baixo: topo igual, base desce.
    regiao = (ox + 40, oy + 80, ox + 560, oy + 220)
    moldura_aberto = bbox_cor(aberto, regiao, (230, 126, 34))
    moldura_crescido = bbox_cor(crescido, regiao, (230, 126, 34))
    registrar("titulo 1 linha: moldura cresce pra baixo sem subir",
              bool(moldura_aberto and moldura_crescido)
              and abs(moldura_crescido[1] - moldura_aberto[1]) <= 3
              and moldura_crescido[3] > moldura_aberto[3] + 8,
              f"aberto={moldura_aberto} crescido={moldura_crescido}")
    # Segunda linha dentro da moldura: tinta abaixo da
    # primeira e acima da base da moldura crescida.
    if moldura_crescido:
        faixa2 = (regiao[0], regiao[1] + moldura_aberto[3] + 2,
                  regiao[2], regiao[1] + moldura_crescido[3])
        largura, altura = bbox_tinta(crescido, faixa2)
        registrar("titulo 1 linha: segunda linha dentro da moldura",
                  largura > 30 and altura > 5,
                  f"tinta segunda linha {largura}x{altura}")
    t.tecla("Escape")


def cenario_titulo_maiusculo(t):
    """Foto registrada: título maiúsculo cortado pela moldura,
    letra digitada nascendo abaixo da linha do título."""
    t.abrir(t.saida / "titulo-maiusculo.pdf")
    t.clicar(326, 75)  # mesa Editar
    time.sleep(0.8)
    base = t.captura("titmai-01-aberto")
    x, y = t.pdf_xy(297, 52)  # meio do título
    t.duplo(x, y)
    time.sleep(0.5)
    aberto = t.captura("titmai-02-editando")
    t.tecla("ctrl+End")
    t.digitar(" SIM")
    time.sleep(0.5)
    digitado = t.captura("titmai-03-digitado")
    # Moldura laranja tem de abraçar a tinta inteira do
    # título: nenhum pixel escuro do título fora dela.
    from PIL import Image
    for nome, caminho in (("aberto", aberto), ("digitado", digitado)):
        caixa = caixa_laranja(caminho)
        img = Image.open(caminho).convert("RGB")
        regiao = (t.origem[0] + 200, t.origem[1] + 20,
                  t.origem[0] + 400, t.origem[1] + 110)
        fora = 0
        dentro = 0
        for yy in range(regiao[1], regiao[3]):
            for xx in range(regiao[0], regiao[2]):
                if sum(img.getpixel((xx, yy))) < 300:
                    if caixa and caixa[0] <= xx <= caixa[2] and caixa[1] <= yy <= caixa[3]:
                        dentro += 1
                    else:
                        fora += 1
        registrar(f"titulo maiusculo: tinta inteira dentro da moldura ({nome})",
                  caixa is not None and fora < 20 and dentro > 200,
                  f"caixa={caixa} dentro={dentro} fora={fora}")
    t.tecla("Escape")


def cenario_editar_sair(t):
    """Fotos registradas: editando "2999..." em duas linhas,
    ao sair o "29" separava e o conjunto descia. Editar,
    sair e cópia salva têm de mostrar o mesmo."""
    t.abrir(t.saida / "titulo.pdf")
    t.clicar(326, 75)  # mesa Editar
    time.sleep(0.8)
    x, y = t.pdf_xy(300, 114)  # segmento "29"
    t.duplo(x, y)
    time.sleep(0.5)
    t.tecla("ctrl+End")
    t.digitar("9" * 60)
    t.xdo("mousemove", "700", "650")  # ponteiro fora das faixas
    time.sleep(0.5)
    editando = t.captura("editsair-01-editando")
    t.tecla("Escape")
    t.clicar(700, 650)  # desseleciona: some a moldura
    time.sleep(0.5)
    fora = t.captura("editsair-02-fora")
    regiao = (t.origem[0] + 285, t.origem[1] + 70,
              t.origem[0] + 575, t.origem[1] + 190)
    bandas_e = bandas_tinta(editando, regiao)
    bandas_f = bandas_tinta(fora, regiao)
    iguais = (len(bandas_e) == len(bandas_f) and len(bandas_e) >= 2
              and all(abs(a[0] - b[0]) <= 3 and abs(a[1] - b[1]) <= 3
                      for a, b in zip(bandas_e, bandas_f)))
    registrar("editar x sair: mesmas linhas, mesmo lugar ao sair",
              iguais, f"editando={bandas_e} fora={bandas_f}")
    copia = t.saida / "editsair-copia.pdf"
    t.salvar_copia(copia)
    texto = texto_pdf(copia) if copia.exists() else ""
    registrar("editar x sair: copia salva rele o segmento junto",
              "2999999999" in texto.replace("\n", "").replace(" ", ""),
              repr(texto[:160]))
    # Cópia renderizada: mesmas faixas de linha da prévia.
    prefixo = t.saida / "editsair-copia-render"
    subprocess.run(["pdftoppm", "-png", "-r", "72", "-f", "1", "-l", "1",
                    str(copia), str(prefixo)], capture_output=True)
    render = Path(str(prefixo) + "-1.png")
    bandas_c = (bandas_tinta(render, (285, 70, 575, 190))
                if render.exists() else [])
    iguais_c = (len(bandas_c) == len(bandas_f) and len(bandas_c) >= 2
                and all(abs(a[0] - b[0]) <= 5
                        and abs(a[1] - b[1]) <= 4
                        for a, b in zip(bandas_c, bandas_f)))
    registrar("editar x sair: copia renderizada igual a previa",
              iguais_c, f"copia={bandas_c} fora={bandas_f}")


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
        [str(medidor), str(t.saida / "chave.pdf"),
         str(t.saida / "sujeira.pdf"),
         str(t.saida / "misturado.pdf"),
         str(t.saida / "telefone.pdf"),
         str(RAIZ / "testes/ficha-ficticia.pdf")],
        capture_output=True, text=True, env=env)
    print(r.stdout)
    registrar("reconhecimento: sujeira fora, palavra curta dentro",
              "sujeira.pdf" in r.stdout and "blocos=2" in r.stdout.split("sujeira.pdf")[1].split("==")[0])
    registrar("reconhecimento: misturado sem sobreposição nem vazio",
              "misturado.pdf" in r.stdout and "sobrep_fortes=0" in r.stdout
              and "blocos_vazios=0" in r.stdout)
    registrar("reconhecimento: ficha 6 campos, 3 caixinhas, 1 imagem",
              "campos=6 caixinhas=3 imagens=1" in r.stdout)
    registrar("reconhecimento: telefone 4 campos, 2 caixinhas",
              "campos=4 caixinhas=2" in r.stdout)
    registrar("reconhecimento: chave de estilo sem engolir vizinho",
              "chave.pdf" in r.stdout
              and "blocos=9" in r.stdout.split("chave.pdf")[1].split("==")[0],
              "casa|GRANDE|casa + AULA|29 + a|ONU|anunciou")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--reais", action="store_true")
    ap.add_argument("--so-margem", action="store_true",
                    help="so o cenario da margem")
    ap.add_argument("--so-titulo-maiusculo", action="store_true",
                    help="so o cenario do titulo maiusculo")
    ap.add_argument("--so-editar-sair", action="store_true",
                    help="so o cenario editar x sair")
    ap.add_argument("--so-borda", action="store_true",
                    help="só o cenário da borda na primeira letra")
    ap.add_argument("--so-design", action="store_true",
                    help="só o cenário de design da barra (antes/depois)")
    ap.add_argument("--so-ficha", action="store_true",
                    help="só o cenário da ficha fictícia")
    ap.add_argument("--so-menu", action="store_true",
                    help="só o cenário de menu e alças")
    ap.add_argument("--saida", default="/tmp/bigpdfeditor-teste-gui")
    args = ap.parse_args()
    saida = Path(args.saida)
    saida.mkdir(parents=True, exist_ok=True)
    gerar_sinteticos(saida)
    t = Tela(saida)
    try:
        if args.so_margem:
            cenario_margem(t)
            print(f"\n{len(OKS)} OK, {len(FALHAS)} falhas. Capturas em {saida}")
            return 1 if FALHAS else 0
        if args.so_titulo_maiusculo:
            cenario_titulo_maiusculo(t)
            print(f"\n{len(OKS)} OK, {len(FALHAS)} falhas. Capturas em {saida}")
            return 1 if FALHAS else 0
        if args.so_editar_sair:
            cenario_editar_sair(t)
            print(f"\n{len(OKS)} OK, {len(FALHAS)} falhas. Capturas em {saida}")
            return 1 if FALHAS else 0
        if args.so_borda:
            cenario_borda_primeira_letra(t)
            print(f"\n{len(OKS)} OK, {len(FALHAS)} falhas. Capturas em {saida}")
            return 1 if FALHAS else 0
        if args.so_design:
            cenario_design_barra(t)
            print(f"\n{len(OKS)} OK, {len(FALHAS)} falhas. Capturas em {saida}")
            return 1 if FALHAS else 0
        if args.so_ficha:
            cenario_ficha(t)
            print(f"\n{len(OKS)} OK, {len(FALHAS)} falhas. Capturas em {saida}")
            return 1 if FALHAS else 0
        if args.so_menu:
            cenario_menu_alcas(t)
            print(f"\n{len(OKS)} OK, {len(FALHAS)} falhas. Capturas em {saida}")
            return 1 if FALHAS else 0
        cenario_telefone(t)
        cenario_declaracao(t)
        cenario_vizinhos(t)
        cenario_estica_suave(t)
        cenario_margem(t)
        cenario_ficha(t)
        cenario_paragrafo(t)
        cenario_fonte_painel(t)
        cenario_limite_e_crescer(t)
        cenario_empurra(t)
        cenario_menu_alcas(t)
        cenario_guias(t)
        cenario_caixa_enter_encolhida(t)
        cenario_titulo(t)
        cenario_borda_primeira_letra(t)
        cenario_caixa_selecionada(t)
        cenario_titulo_uma_linha(t)
        cenario_titulo_maiusculo(t)
        cenario_editar_sair(t)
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
