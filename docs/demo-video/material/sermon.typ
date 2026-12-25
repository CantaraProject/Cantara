#set page(width: 320mm, height: 180mm, margin: (x: 30mm, y: 22mm), fill: rgb("#fbf7ef"))
#set text(font: "Libertinus Serif", size: 26pt, fill: rgb("#26303d"))
#let gold = rgb("#b07a2a")
#let slide(kicker, title, body) = {
  place(top + left, dx: -30mm, dy: -22mm, rect(width: 5mm, height: 180mm, fill: gold))
  text(font: "Inter", size: 13pt, fill: gold, weight: "semibold", tracking: 2pt, upper(kicker))
  v(3mm)
  text(size: 46pt, weight: "bold", title)
  v(7mm)
  body
}
#place(top + left, dx: -30mm, dy: -22mm, rect(width: 320mm, height: 180mm, fill: gradient.linear(rgb("#16233f"), rgb("#4b3b62"), rgb("#c5824a"), angle: 60deg)))
#align(center + horizon)[
  #text(font: "Inter", size: 14pt, fill: rgb("#f3d7a6"), tracking: 4pt, weight: "semibold")[SUNDAY SERMON]
  #v(4mm)
  #text(size: 72pt, weight: "bold", fill: white)[Grace That Finds Us]
  #v(2mm)
  #text(size: 28pt, style: "italic", fill: rgb("#f6e9d4"))[Luke 15:1–7]
]
#pagebreak()
#slide("The text", "The Lost Sheep")[
  #text(size: 31pt, style: "italic")["What man of you, having an hundred sheep, if he lose one of them, doth not leave the ninety and nine in the wilderness, and go after that which is lost, until he find it?"]
  #v(6mm)
  #text(size: 20pt, fill: gold)[Luke 15:4 (King James Version)]
]
#pagebreak()
#slide("Outline", "Three Movements of Grace")[
  #set text(size: 32pt)
  #grid(columns: (16mm, 1fr), row-gutter: 11mm,
    text(fill: gold, weight: "bold")[1], [Grace *notices* – one is missing],
    text(fill: gold, weight: "bold")[2], [Grace *seeks* – until it finds],
    text(fill: gold, weight: "bold")[3], [Grace *rejoices* – and calls the neighbours],
  )
]
