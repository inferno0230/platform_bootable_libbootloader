#ifndef __EFISCM_H__
#define __EFISCM_H__

#include "types.h"

/*
 * Macro Declarations
 */
#define QCOM_SCM_PROTOCOL_REVISION 0x0000000000040001
#define SCM_MAX_NUM_PARAMETERS 10
#define SCM_MAX_NUM_RESULTS 4

/*
 * External Variables
 */
// extern EfiGuid gQcomScmProtocolGuid;

typedef enum APP_COMMAND_TYPE : uint32_t {
    APP_START_APP_CMD = 0x01,
    APP_SHUTDOWN_CMD,
    APP_QUERY_APPID_CMD,
    APP_REGISTER_LISTENER_CMD,
    APP_DEREGISTER_LISTENER_CMD,
    APP_SEND_DATA_CMD,
    APP_LISTENER_DATA_RSP_CMD,
    APP_LOAD_EXTERNAL_ELF_CMD,
    APP_UNLOAD_EXTERNAL_ELF_CMD,
    APP_GET_APP_STATE_CMD,
    APP_LOAD_SERV_IMAGE_CMD,
    APP_UNLOAD_SERV_IMAGE_CMD,
    APP_REGION_NOTIFICATION_CMD,
    APP_REGISTER_LOG_BUF_COMMAND,
    APP_PROVISION_RPMB_KEY_COMMAND,
    APP_RPMB_ERASE_COMMAND,
    APP_RPMB_CHECK_PROV_STATUS_COMMAND,
    APP_QUERY_EMBEDDED_IMAGES_SUPPORT_CMD,
    APP_START_EMBEDDED_APP_CMD,
    APP_START_TZTESTEXEC_APP_CMD
} AppCmdType;

typedef EfiStatus (*QcomScmListenerCallbackPtr)
(
   void      *CallbackHandle,
   void      *SharedBufferPtr,
   uint32_t  SharedBufferlen
);

typedef struct EfiScmProtocol EfiScmProtocol;

struct EfiScmProtocol {
    uint64_t revision;
    EfiStatus (*scm_sys_call)(EfiScmProtocol *self, void *cmd);
    EfiStatus (*scm_fast_call2)(EfiScmProtocol *self, uint32_t id, uint32_t param0, uint32_t param1);
    EfiStatus (*scm_get_version)(EfiScmProtocol *self, uint32_t *version);
    EfiStatus (*scm_register_callback)(EfiScmProtocol *self, uint32_t listener_id, QcomScmListenerCallbackPtr callback_ptr, void *callback_handle, uint8_t *shared_buffer_ptr, size_t shared_buffer_len);
    EfiStatus (*scm_send_command)(EfiScmProtocol *self, AppCmdType cmd_id, uint32_t *app_id, void *req, size_t req_len, void *rsp, size_t rsp_len);
    EfiStatus (*scm_exit_boot_services_handler)(EfiScmProtocol *self);
    EfiStatus (*scm_sip_sys_call)(EfiScmProtocol *self, uint32_t smc_id, uint32_t param_id, uint64_t parameters[SCM_MAX_NUM_PARAMETERS], uint64_t results[SCM_MAX_NUM_RESULTS]);
    EfiStatus (*scm_deregister_callback)(EfiScmProtocol *self, uint32_t listener_id);
    EfiStatus (*scm_get_client_env)(EfiScmProtocol *self, void *client_env_object);
    EfiStatus (*scm_qsee_sys_call)(EfiScmProtocol *self, uint32_t smc_id, uint32_t param_id, uint64_t parameters[SCM_MAX_NUM_PARAMETERS], uint64_t results[SCM_MAX_NUM_RESULTS]);
};

#endif /* __EFISCM_H__ */