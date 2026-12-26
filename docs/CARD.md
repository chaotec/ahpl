Lines: `op d a b`. a: `3` cell, `#5` lit, `"s"` str, `@f` fn, `_` drop. Cells local from 0; params 0..n-1; default 0. Indent = block (fn body too). `;` comment.
@f n        fn(n params), n required (`@main 0`)
= d a       d=a
+ d a b     d=a+b (also - * / % & | x << >>)
== d a b    d=a==b (also != < <= > >=)
- d a       d=-a
~ d a       d=~a
l d a i     d=a[i]
s a i v     a[i]=v
c d @f a..  d=f(...)
p a         print, no newline
r [a]       return
? c         if: block; `:` else
^ c         while
c           a | op a b
