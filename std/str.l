LF :: '\n'
S  :: ' '

-- Cut string on newlines
cutLF:]?&:}10(|*+\&`{)&+&=
-- Cut on scalar, default is space
cut:' '&:{{(]?&:}x(|*+\&`{)&+&=)y}}
-- Join boxed strings with string delim., default is space
strjn:' '&:(#&[}<&[,":&`;])
-- Encode UTF-8 to bytes (assumes valid)
u8e:{{
    n:{+/@99]128 2048 65536<:\y
    l:(+<.y%64^`}n)+0 192 224 240~n-1
    f:(4-n)=\0 1 2 3
    c:128+64|y%\262144 4096 64 1
    b:(l*"f)+c*|f
    [`C]b#@,(4-n)<:\0 1 2 3
}}
-- Decode UTF-8 from bytes
u8d:{{
    m:|2=y%64
    s:m#`[]RANGEI-`~#y -- no unindices symbol
    b:y#m
    n:{+/@2]192 224 240<:\b
    p:(y,'\0\0\0')~s+@0 1(0 1 2 3)
    f:(4,#b)$[`B]1 0 0 0
    d:(f*"b-0 192 224 240~}n)+64|p*|f
    w:(n>\0 1 2 3)*+64^`0>.(}n)-\0 1 2 3
    +/@2=w*+d
}}
