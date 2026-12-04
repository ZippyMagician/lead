[cutLF:]:[]import'str'
in:cutLF[]I
-- Part 1
P1:{{
s:y
{".{{*/2>(:#?(]#`a<:))"=(y,_)$(]{`#+y-y|#)s}}0.
}}
+/P1":in
-- Part 2: woo yeah baby, just let it rip!
P1 (]#10|&=)[]I

-- felt like making an expl for future me for this one
--   do / until (".)
--     inc n (length of repeating run)
--     =(y,_)$(]{`#+y-y|#)s
--       reshape into rows, each row is a non overlapping run of length n. then transpose
--       reshape doesn't fill for a '_' rank, so the first part to pad is necessary
--     each row (")
--       ]#`a<:
--         filter each row for roygbv only
--       #?
--         number of unique elements
--     */2>
--       all are 1 or 0 characters
-- The idea is when the correct n is reached, each row after transposition is only the same character
-- as ? and ' ' (fill char) are filtered out. Thus, we can return that n as the correct answer
