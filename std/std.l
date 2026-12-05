-- Old: Use monadic #:
enc:()&{{(*/0=,y):x)(x,`2|y)v y%2}}@=@1
-- Identity matrix
id:=\`~
-- J's dyadic ;
jn:{{((`X=[?]x):x	<x),(`X=[?]y):y)<y}}
-- More specialized ;
cmb:{{(x=@(#$)y):x;y)x,@_y}}

[]RANGEI:0
-- Convert boolean list into coordinates
mkC1:~&##]
-- Convert boolean matrix into list of coordinates
mkC2:]#&:,`&:,:2_$,\@~/&$
