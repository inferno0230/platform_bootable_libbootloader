#ifndef __NL_TYPES_H__
#define __NL_TYPES_H__

#include <gbl/defs.h>

__BEGIN_DECLS

typedef void* nl_catd;
#define NL_SETD 1
#define NL_CAT_LOCALE 1

nl_catd catopen(const char* name, int oflag);
char* catgets(nl_catd catd, int set_id, int msg_id, const char* s);
int catclose(nl_catd catd);

__END_DECLS

#endif  // __NL_TYPES_H__
