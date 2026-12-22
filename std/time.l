-- days since 1970-01-01 (ISO) from int
-- <https://howardhinnant.github.io/date_algorithms.html#days_from_civil>
dfc:{{
    z:y+719468
    e:z%146097
    d:z-146097*e
    a:((d+d%36524)-(d%1460)+d%146096)%365
    o:d-((365*a)+a%4)-a%100
    p:(2+5*o)%153
    dy:1+o-(2+153*p)%5
    mo:1+12|p+2
    yr:(a+400*e)+mo<3
    (=yr),mo,@=dy
}}
-- ISO to days since 1970-01-01
-- <https://howardhinnant.github.io/date_algorithms.html#civil_from_days>
cfd:{{
    [ys:ms:ds]:=y
    a:ys-ms<3
    o:(ds-1)+(2+153*12|ms+9)%5
    (o+(365*a)+(a%4)+a%400)-719468+a%100
}}
-- ISO weekday (Mon=1..)
day:1+7|3+
-- secs to time since 00:00:00 (hh:mm:ss)
hms:{{(y%3600),(60|y%60),60|y}}
