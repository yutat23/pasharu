// macOS 13 以降ではアプリ本体をログイン項目として登録できる。
#import <Foundation/Foundation.h>
#import <ServiceManagement/ServiceManagement.h>

int pasharu_login_status(void) {
    @autoreleasepool {
        if (![NSBundle.mainBundle.bundleURL.pathExtension isEqualToString:@"app"]) return -1;
        if (@available(macOS 13.0, *)) {
            switch (SMAppService.mainAppService.status) {
                case SMAppServiceStatusNotRegistered: return 0;
                case SMAppServiceStatusEnabled: return 1;
                case SMAppServiceStatusRequiresApproval: return 2;
                case SMAppServiceStatusNotFound: return 3;
                default: return -1;
            }
        }
        return -1;
    }
}

int pasharu_set_login(int enabled) {
    @autoreleasepool {
        if (@available(macOS 13.0, *)) {
            SMAppService *service = SMAppService.mainAppService;
            NSError *error = nil;
            BOOL ok = enabled ? [service registerAndReturnError:&error] : [service unregisterAndReturnError:&error];
            if (ok || (enabled && service.status == SMAppServiceStatusRequiresApproval)) return 0;
            return error.code ? (int)error.code : -1;
        }
        return -1;
    }
}
