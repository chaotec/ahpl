package main
import "fmt"
func main(){ n := 200000; a := make([]byte, n); for i := range a { a[i] = 1 }; for p := 2; p*p < n; p++ { if a[p] == 1 { for j := p*p; j < n; j += p { a[j] = 0 } } }; c := 0; for _, v := range a { if v == 1 { c++ } }; fmt.Println(c) }
