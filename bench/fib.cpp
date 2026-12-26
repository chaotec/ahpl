#include <cstdio>
long fib(long n){ if (n < 2) return n; return fib(n-1) + fib(n-2); }
int main(){ std::printf("%ld\n", fib(30)); return 0; }
