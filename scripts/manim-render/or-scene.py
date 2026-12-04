"""The fixture scene the companion journey renders.

Two animations, and the second one is the point: a renderer that ignores the animation and
captures a still would write one frame repeated, which no file-size check would notice. The
journey compares the first and last frame for exactly that reason.

It is also written the way a person writes a Manim scene — Manim's own objects, Manim's own
animations — because the adapter adds a file move and nothing else.
"""
from manim import *


class OrgTitle(Scene):
    def construct(self):
        title = Text("OR", color=WHITE, font_size=96)
        subtitle = Text("rendered by Manim", color=GREY_B, font_size=28)
        subtitle.next_to(title, DOWN, buff=0.4)
        self.play(Write(title), run_time=1)
        self.play(FadeIn(subtitle, shift=UP), run_time=0.8)
        self.play(title.animate.scale(1.4), run_time=0.8)
        self.wait(0.4)
