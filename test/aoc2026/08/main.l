[cutLF:cut]:[]import'str'
[]RANGEI:0
[S:s:l]:(:>|.cut)":cutLF[]I
S:>S
s:10#.'0'-`>s
l:10#.'0'-`>l
-- Part 1
P1:{{
i:0
n:s+l
l{(}s)}{{y,|.(i:i+1){i}y}}".(n<#&])S
}}
P1()
-- Part 2
G:{{
(y<#x):x~y
x {{ -- no early returning, so I wrap this as a block
    j:2%`+<.}%:{8*y-#x
    o:y-(#x)+2%` j*{j
    x G o-`+:j
}} y
}}
(S G)"99999999999999+s+~l
