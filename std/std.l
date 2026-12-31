-- J's dyadic ;
jn:{{((`X=[?]x):x	<x),(`X=[?]y):y)<y}}
-- Ravel deep (through boxes), use rd/ X as sub. for , I
rd:{{((`X=[?]x):v/":x	,x),(`X=[?]y):v/":y),y}}
-- Convert boolean list into coordinates
mkC1:~&##]
-- Convert boolean matrix into list of coordinates
mkC2:(,=)#`&:,:2 _$,\@~/&$
-- Enumerations, integer on left (default 0) and boxed strings on right
-- NOTE: '$.' works for eval, but it would be nice to have a symbol or some better way
enum:]({{(']%::%'!x,y)$.()}}@0)0&:[+[]RANGEI-`~&#&]
