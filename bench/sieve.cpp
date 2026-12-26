#include <cstdio>
#include <vector>
int main(){ int n=200000; std::vector<int> a(n,1); for(int p=2;p*p<n;p++){ if(a[p]) for(int j=p*p;j<n;j+=p) a[j]=0; } int c=0; for(int i=0;i<n;i++) if(a[i]) c++; std::printf("%d\n", c); return 0; }
