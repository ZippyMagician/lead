-- Split on newlines
cutLF:]?&:}10(|*+\&`{)&+&=
-- Decode to integers
in:10#.('0'-`)":cutLF[]I
-- Dedup'd input
uniq:?in
-- Sieve representing counts
sieve:+/@_"+uniq=\in
-- Part 1
*/3{ uniq~>:sieve
-- Part 2
*/3{ uniq~<:sieve

-- in ayr, iirc there was a symbol to group on equality? I believe it was 'keys'
