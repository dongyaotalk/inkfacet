#set page(width: 400pt, height: 200pt, margin: 0pt, fill: white)
#set text(font: "InkFacet Sample", size: 15pt, lang: "zh", fallback: false)
#show math.equation: set text(font: "New Computer Modern Math", size: 24pt)
#let teal = rgb("#007875")
#let rust = rgb("#b84222")
#place(top + left, dx: 22pt, dy: 22pt, text(size: 26pt)[圆与弦])
#place(top + left, dx: 22pt, dy: 71pt)[圆心到弦的距离越短，弦越长。]
#place(top + left, dx: 22pt, dy: 102pt)[弦长 #text(font: "Libertinus Serif")[L] · 半径 #text(font: "Libertinus Serif")[r] · 距离 #text(font: "Libertinus Serif")[d]]
#place(top + left, dx: 22pt, dy: 140pt)[$L = 2 sqrt(r^2 - d^2)$]
#place(top + left, dx: 258pt, dy: 40pt, circle(radius: 60pt, stroke: 1.4pt + teal))
#place(top + left, dx: 318pt, dy: 100pt, line(end: (48pt, 36pt), stroke: 0.7pt + teal))
#place(top + left, dx: 318pt, dy: 100pt, line(end: (0pt, 36pt), stroke: 0.7pt + teal))
#place(top + left, dx: 270pt, dy: 136pt, line(length: 96pt, stroke: 1.6pt + rust))
#place(top + left, dx: 230pt, dy: 166pt, line(end: (60pt, -30pt), stroke: 0.5pt + rust))
#place(top + left, dx: 312pt, dy: 94pt, image("mark.png", width: 12pt))
