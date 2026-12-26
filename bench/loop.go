package main
import "fmt"
func main(){ var s, i int64; for i = 0; i < 10000000; i++ { s += i % 7 }; fmt.Println(s) }
