#ifndef __UNISTD_H__
#define __UNISTD_H__

#include <gbl/defs.h>
#include <stddef.h>

__BEGIN_DECLS

int getentropy(void* buffer, size_t length);

__END_DECLS

#endif  // __UNISTD_H__
