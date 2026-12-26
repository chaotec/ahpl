package main
import "fmt"
func main(){ n := 500000; a := make([]int64, n); for i := 0; i < n; i++ { a[i] = int64(i) }; var s int64; for i := 0; i < n; i++ { s += a[i]*3+1 }; fmt.Println(s) }
