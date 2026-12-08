-- Identity matrix
id:=\`~
-- J's dyadic ;
jn:{{((`X=[?]x):x	<x),(`X=[?]y):y)<y}}
-- More specialized ;
cmb:{{(x=@(#$)y):x;y)x,@_y}}
-- Ravel deep (through boxes), use rd/ X as sub. for , I
rd:{{((`X=[?]x):v/":x	,x),(`X=[?]y):v/":y),y}}

[]RANGEI:0
-- Convert boolean list into coordinates
mkC1:~&##]
-- Convert boolean matrix into list of coordinates
mkC2:]#&:,`&:,:2_$,\@~/&$
