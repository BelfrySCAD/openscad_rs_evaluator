module show(font) {
    for (direction = ["ltr", "ttb"]) {
        echo(font, direction, textmetrics("ABCD", font = font, direction = direction));
        for (c = "ABCD") echo(c, render() { text(c, font = font, direction = direction, $fn = 4); });
    }
    echo(fontmetrics(font = font));
}
for (f = ["Odd Quad", "Odd Quad V", "Odd Typo", "Odd Win", "Odd Mac", "Odd Cubic", "Odd Cubic V"]) show(f);
echo(fontmetrics(font = "Odd Units").font);
