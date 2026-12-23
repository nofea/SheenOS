# The one font that the shell draws with (decision 35), without the other eleven and
# fontconfig, which nothing uses yet. The font must stay unmodified to keep its name,
# and its licence has to travel with it (OFL 1.1).
PACKAGES =+ "liberation-sans-regular"
FILES:liberation-sans-regular = " \
    ${datadir}/fonts/ttf/LiberationSans-Regular.ttf \
    ${datadir}/doc/${BPN}/LICENSE \
"
