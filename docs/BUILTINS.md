# AHPL v2 Builtins (send only the group a task needs)

## core / io
putchar exit sleep_ms now_ms syscall
## memory
alloc byte setbyte buf blen bget bset heap hbuf
## files / args
readfile writefile chmod argc arg
## net
tcp_listen tcp_accept fd_read fd_write fd_close fork
## prelude (auto-included, call with c)
print_int strlen prints str_eq str_copy str_cat str_find str_starts atoi mem_copy mem_set
