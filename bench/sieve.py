n = 200000
a = bytearray([1]) * n
p = 2
while p * p < n:
    if a[p] == 1:
        for j in range(p*p, n, p): a[j] = 0
    p += 1
print(sum(a))
