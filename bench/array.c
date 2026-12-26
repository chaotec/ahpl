#include <stdio.h>
#include <stdlib.h>
int main(void){ int n=500000; long *a=malloc(n*sizeof(long)); for(int i=0;i<n;i++) a[i]=i; long s=0; for(int i=0;i<n;i++) s += a[i]*3+1; printf("%ld\n", s); free(a); return 0; }
