module show(font) {
    for (direction = ["ltr", "ttb"]) {
        echo(font, direction, textmetrics("ABCDE", font = font, direction = direction));
        for (c = "ABCDE") echo(c, render() { text(c, font = font, direction = direction, $fn = 4); });
    }
    echo(fontmetrics(font = font));
}
for (f = ["Odd Quad", "Odd Quad V", "Odd Typo", "Odd Win", "Odd Mac", "Odd Cubic", "Odd Cubic V", "Odd Line", "Odd Typo Line", "Odd Low", "Odd Empty"]) show(f);
for (f = ["Odd Units", "Odd Bare", "Odd Bitmaps", "Odd Old Bitmaps"]) echo(fontmetrics(font = f).font);
for (f = ["Odd English", "Odd Roman", "Odd 21", "Odd WWS"]) echo(fontmetrics(font = f).font);
