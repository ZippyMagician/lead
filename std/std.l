-- Use monadic #:
enc:()&{{(*/0=,y):x)(x,`2|y)v y%2}}@=@1
-- Identity matrix
id:=\`~
-- J's dyadic ;
jn:{{((`X=[?]x):x	<x),(`X=[?]y):y)<y}}
-- More specialized ;
cmb:{{(x=@(#$)y):x;y)x,@_y}}

-- For []IO:0, use []RANGEI:0
-- Convert boolean list into coordinates ([]IO:1)
mkC1:~&##]
-- Convert boolean matrix into list of coordinates ([]IO:1)
mkC2:]#&:,`&:,:2_$,\@~/&$
