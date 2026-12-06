s:[]import'str'
]i:(_1}1})":s.cut>s.cutLF[]I
-- Part 1
A:{{ -- Parses 'A->B'
[a:::b]:y
((0=#x)*'0'=a):b
(#x):x+(x=a)*b-@+a
x
}}
dec::+10#.'0'-`
enc:((:|*\0=)#`])&((12$[)#:]) -- there's no monadic scalar fill for #:
F:{{ -- Main parser, takes 1 tok.
(*/'bksp',:y):_1}x
(*/'oct',:y):(#x):'0'++8 enc dec x	()
('*',:y):(#x):'0'++10 enc(1}y)*@dec x	()
('/',:y):(#x):'0'++10 enc(1}y)%`@dec x	()
(*/'->',:y):x A y
x,y
}}
P1:{{ -- Incrementally parse each tok.
S:()
{{S:S F y}}":y
(#S):dec S	0
}}
-- Sum possible results from 1->3 len combs.
+/?(P1"1 _$i),(P1"2 _$,\` i),(P1"3 _$i,\,\` i)
-- Part 2
F2:{{
r:x F y
(4<#r):x	r
}}
G:{{
r:('0'++10 enc x)F2 y
(#r):dec r	0
}}
-- Continue until nothing new
R:{{
nx:?,y G&:>\i
new:?nx#|nx,:x
(0=#new):x	(x,new)R new
}}
+/0 R 0

-- found a lot of bugs while implementing this one..
-- sigh
