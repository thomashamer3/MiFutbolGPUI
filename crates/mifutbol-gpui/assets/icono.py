"""Dibuja el icono de MiFutbolGPUI: un balón cobrizo del que salen pistas de circuito.

Genera `mifutbol.ico` (Windows) y `instalador/mifutbol-gpui.png` (Linux).
Uso, con Pillow instalado: python crates/mifutbol-gpui/assets/icono.py
"""

import math
from pathlib import Path

from PIL import Image, ImageDraw

COBRE = (240, 140, 66), (196, 82, 24)
NOCHE = (27, 45, 84), (9, 16, 36)
TAMANOS = (256, 128, 64, 48, 40, 32, 24, 20, 16)


def unitario(v):
    largo = math.hypot(*v)
    return tuple(x / largo for x in v)


def entre(a, b, t):
    """Punto de la esfera a una fracción `t` del camino de `a` a `b`."""
    return unitario(tuple(x * (1 - t) + y * t for x, y in zip(a, b)))


def centros():
    """Centros de los 12 pentágonos del balón, con uno de frente y en punta hacia arriba."""
    z, r = 1 / math.sqrt(5), 2 / math.sqrt(5)
    anillo = lambda signo, desfase: [
        (r * math.cos(math.radians(desfase + 72 * i)), r * math.sin(math.radians(desfase + 72 * i)), signo * z)
        for i in range(5)
    ]
    return [(0, 0, 1), *anillo(1, 90), *anillo(-1, 54), (0, 0, -1)]


CENTROS = centros()
LADO = math.dist(CENTROS[0], CENTROS[1]) * 1.05


def degradado(lado, colores):
    tira = Image.new("RGB", (1, lado))
    for y in range(lado):
        tira.putpixel((0, y), tuple(round(a + (b - a) * y / (lado - 1)) for a, b in zip(*colores)))
    return tira.resize((lado, lado))


class Mascara:
    """Formas en coordenadas de 0 a 1 sobre una imagen en grises."""

    def __init__(self, lado):
        self.lado = lado
        self.imagen = Image.new("L", (lado, lado))
        self.lapiz = ImageDraw.Draw(self.imagen)

    def punto(self, p):
        return p[0] * self.lado, p[1] * self.lado

    def circulo(self, centro, radio, valor=255):
        (x, y), r = self.punto(centro), radio * self.lado
        self.lapiz.ellipse([x - r, y - r, x + r, y + r], fill=valor)

    def linea(self, puntos, grosor, valor=255):
        self.lapiz.line([self.punto(p) for p in puntos], fill=valor, width=round(grosor * self.lado), joint="curve")
        for p in puntos:
            self.circulo(p, grosor / 2, valor)

    def poligono(self, puntos, valor=255):
        cx, cy = (sum(c) / len(puntos) for c in zip(*puntos))
        puntos = sorted(puntos, key=lambda p: math.atan2(p[1] - cy, p[0] - cx))
        self.lapiz.polygon([self.punto(p) for p in puntos], fill=valor)


def balon(mascara, centro, radio, corte, costura, aro):
    """Disco con los pentágonos y las costuras recortados; `aro` conserva el contorno."""
    plano = lambda p: (centro[0] + radio * p[0], centro[1] - radio * p[1])
    huecos = Mascara(mascara.lado)
    for i, c in enumerate(CENTROS[:6]):
        vecinos = [v for v in CENTROS if 0 < math.dist(c, v) < LADO]
        puntas = [plano(p) for p in (entre(c, v, corte) for v in vecinos) if p[2] > 0]
        if i:
            # Los pentágonos del borde se prolongan hasta salir del disco.
            giro = math.atan2(c[1], c[0])
            puntas += [plano((1.2 * math.cos(giro + d), 1.2 * math.sin(giro + d))) for d in (-0.34, 0.34)]
        huecos.poligono(puntas)
        for v in vecinos:
            if v[2] > -0.1:
                huecos.linea([plano(entre(c, v, corte * 0.9)), plano(entre(c, v, 1 - corte * 0.9))], costura)
    interior = Mascara(mascara.lado)
    interior.circulo(centro, radio - aro)
    mascara.circulo(centro, radio)
    mascara.imagen.paste(0, (0, 0), Image.composite(huecos.imagen, Image.new("L", interior.imagen.size), interior.imagen))


def pistas(mascara, centro, radio, grosor, nodo, hueco):
    """Tres pistas que nacen del contorno y terminan en un nodo."""
    for lado in (-1, 0, 1):
        y = centro[1] + lado * radio * 0.52
        inicio = centro[0] + math.sqrt(radio**2 - (y - centro[1]) ** 2) - 0.01, y
        fin = (0.83, y + lado * 0.115) if lado else (0.89, y)
        mascara.linea([inicio, (0.715, y), fin] if lado else [inicio, fin], grosor)
        mascara.circulo(fin, nodo)
        mascara.circulo(fin, hueco, 0)


def icono(tamano):
    """Cada tamaño tiene su dibujo: cuanto más chico, menos detalle y más grosor."""
    lado = tamano * (16 if tamano <= 64 else 4)
    mascara = Mascara(lado)
    if tamano <= 20:
        balon(mascara, (0.5, 0.5), 0.45, 0.37, 0.045, 0.055)
    elif tamano <= 40:
        balon(mascara, (0.4, 0.5), 0.35, 0.37, 0.04, 0.045)
        pistas(mascara, (0.4, 0.5), 0.35, 0.058, 0.07, 0)
    else:
        balon(mascara, (0.4, 0.5), 0.33, 0.37, 0.022, 0.028)
        pistas(mascara, (0.4, 0.5), 0.33, 0.034, 0.052, 0.024)
    imagen = degradado(lado, NOCHE)
    imagen.paste(degradado(lado, COBRE), (0, 0), mascara.imagen)
    fondo = Image.new("L", (lado, lado))
    ImageDraw.Draw(fondo).rounded_rectangle([0, 0, lado - 1, lado - 1], radius=lado * 0.22, fill=255)
    imagen.putalpha(fondo)
    return imagen.resize((tamano, tamano), Image.LANCZOS)


if __name__ == "__main__":
    aqui = Path(__file__).resolve().parent
    grande, *resto = [icono(t) for t in TAMANOS]
    grande.save(
        aqui / "mifutbol.ico",
        sizes=[(t, t) for t in TAMANOS],
        append_images=resto,
        bitmap_format="bmp",
    )
    grande.save(aqui.parents[2] / "instalador" / "mifutbol-gpui.png", optimize=True)
