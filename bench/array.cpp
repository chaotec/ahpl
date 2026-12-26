#include <cstdio>
#include <vector>
int main(){ int n=500000; std::vector<long> a(n); for(int i=0;i<n;i++) a[i]=i; long s=0; for(int i=0;i<n;i++) s += a[i]*3+1; std::printf("%ld\n", s); return 0; }
