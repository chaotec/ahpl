#include <stdio.h>
#include <stdlib.h>
int main(void){ int n=200000; int *a=malloc(n*sizeof(int)); for(int i=0;i<n;i++) a[i]=1; for(int p=2;p*p<n;p++){ if(a[p]) for(int j=p*p;j<n;j+=p) a[j]=0; } int c=0; for(int i=0;i<n;i++) if(a[i]) c++; printf("%d\n", c); free(a); return 0; }
