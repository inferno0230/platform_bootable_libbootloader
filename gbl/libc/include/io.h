#ifndef __IO_H__
#define __IO_H__

#include <stdio.h>

#define _O_TEXT 0
static inline int _fileno(FILE *f) { return -1; }
static inline int _setmode(int fd, int mode) { return -1; }

#endif
