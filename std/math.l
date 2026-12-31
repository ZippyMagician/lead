PI :: 3.14159265358979323846264338327950288
E  :: 2.71828182845904523536028747135266250

-- Matrix multiplication, pretty bad
mmu:+/&*&:=@1 2@2
-- GCD
gcd:{{
    (*/0=y):+x
    y v y|x
}}
-- LCM
lcm:+&*%gcd
-- Powerset, including empty and full
pst:{{y#|.@1#:[]RANGEI-`~2^`#y}}
-- Powerset, excluding empty and including full
pst2:{{y#|.@1#:~_1+2^`#y}}
-- '#:' that takes scalar left base
encN: :(]#0|\&<)($`&:{#:])
