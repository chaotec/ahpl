#include <cstdio>
int main(){ long s=0,i=0; while(i<10000000){ s += i % 7; i++; } std::printf("%ld\n", s); return 0; }
