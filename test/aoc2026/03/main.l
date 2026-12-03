[cutLF:]:[]import'str'
n:#l:'#'=;cutLF[]I    -- n is side length, l is boolean matrix
-- Part 1
nn:,` n
mk:nn{l}`             -- pads 0, basically a nudge
sl:mk 0,              -- drop up to y'th column (shift columns)
su:mk 0,`             -- drop up to y'th row (shift rows)
sd:mk ,`              -- drop up to y'th column & row (shift diagonal)
]p1:+/+,(l*)"(sl"*su"*sd")~}n
-- Part 2: This code sucks :p
rv:|.@1@`|.
L:rv(3*nn){rv(2*nn){l -- takes cant be negative, so this
sh:nn{L}` n+          -- big nudge, equiv. to mk above
a:0~`                 -- y[0]
b:1~`                 -- y[1]
o2:(a-b),(a+b)
o3:(-b),a
q:sh*sh&o2*sh&o3      -- p1 calculation for specific indices
cnt:(:+/+,)l*q        -- count squares for one q
A:~n-1
B:~n-2
]p2:p1++/,cnt""A,\B   -- over all indices, sum. Add p1

