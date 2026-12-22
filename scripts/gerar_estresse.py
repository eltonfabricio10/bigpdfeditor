#!/usr/bin/env python3
"""Gera PDFs de estresse fictícios (fora do pacote do BigPDFEditor).

Uso: gerar_estresse.py <saida.pdf> <paginas> <largura_px> <qualidade_jpeg>
Cada página: imagem escaneada fictícia (JPEG próprio por página,
10 variantes em rotação) + texto "Pagina N" + "Nome:" com linha.
"""
import io
import random
import sys

from PIL import Image, ImageDraw


def variante(largura, altura, qualidade, semente):
    random.seed(semente)
    img = Image.new("RGB", (largura, altura), (245, 243, 238))
    desenho = ImageDraw.Draw(img)
    passo = max(18, altura // 42)
    for y in range(passo * 3, altura - passo * 3, passo):
        x = largura // 14
        while x < largura * 0.85:
            w = random.randint(largura // 30, largura // 9)
            desenho.rectangle([x, y, x + w, y + passo // 3], fill=(40, 40, 45))
            x += w + largura // 70
    ruido = Image.frombytes(
        "L", (largura, altura), bytes(random.randint(235, 255) for _ in range(largura * altura))
    )
    img = Image.blend(img, Image.merge("RGB", (ruido, ruido, ruido)), 0.08)
    buffer = io.BytesIO()
    img.save(buffer, "JPEG", quality=qualidade)
    return buffer.getvalue()


def gerar(saida, paginas, largura_px, qualidade):
    altura_px = round(largura_px * 842 / 595)
    imagens = [variante(largura_px, altura_px, qualidade, 100 + i) for i in range(10)]
    # Objetos: 1 catálogo, 2 pages, 3 fonte; por página: página,
    # conteúdo, imagem.
    total = 3 + paginas * 3
    offsets = [0] * (total + 1)
    with open(saida, "wb") as arquivo:
        arquivo.write(b"%PDF-1.5\n%\xe2\xe3\xcf\xd3\n")

        def objeto(numero, corpo):
            offsets[numero] = arquivo.tell()
            arquivo.write(b"%d 0 obj\n" % numero)
            arquivo.write(corpo)
            arquivo.write(b"\nendobj\n")

        filhos = b" ".join(b"%d 0 R" % (4 + i * 3) for i in range(paginas))
        objeto(1, b"<< /Type /Catalog /Pages 2 0 R >>")
        objeto(2, b"<< /Type /Pages /Kids [" + filhos + b"] /Count %d >>" % paginas)
        objeto(
            3,
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica "
            b"/Encoding /WinAnsiEncoding >>",
        )
        for i in range(paginas):
            pagina, conteudo, imagem = 4 + i * 3, 5 + i * 3, 6 + i * 3
            jpeg = imagens[i % len(imagens)]
            objeto(
                pagina,
                b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] "
                b"/Resources << /Font << /F1 3 0 R >> /XObject << /Im %d 0 R >> >> "
                b"/Contents %d 0 R >>" % (imagem, conteudo),
            )
            fluxo = (
                b"q 595 0 0 842 0 0 cm /Im Do Q\n"
                b"BT /F1 14 Tf 56 760 Td (Pagina %d) Tj ET\n"
                b"BT /F1 12 Tf 56 720 Td (Nome:) Tj ET\n"
                b"0.7 w 130 718 m 400 718 l S\n" % (i + 1)
            )
            objeto(
                conteudo,
                b"<< /Length %d >>\nstream\n" % len(fluxo) + fluxo + b"endstream",
            )
            objeto(
                imagem,
                b"<< /Type /XObject /Subtype /Image /Width %d /Height %d "
                b"/ColorSpace /DeviceRGB /BitsPerComponent 8 "
                b"/Filter /DCTDecode /Length %d >>\nstream\n"
                % (largura_px, altura_px, len(jpeg))
                + jpeg
                + b"\nendstream",
            )
        inicio_xref = arquivo.tell()
        arquivo.write(b"xref\n0 %d\n" % (total + 1))
        arquivo.write(b"0000000000 65535 f \n")
        for numero in range(1, total + 1):
            arquivo.write(b"%010d 00000 n \n" % offsets[numero])
        arquivo.write(
            b"trailer\n<< /Size %d /Root 1 0 R >>\nstartxref\n%d\n%%%%EOF\n"
            % (total + 1, inicio_xref)
        )


if __name__ == "__main__":
    gerar(sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), int(sys.argv[4]))
