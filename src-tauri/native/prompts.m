#import <AppKit/AppKit.h>
#include <sys/socket.h>
#include <sys/un.h>
#include <libproc.h>
#include <unistd.h>

// Check both ends of this private connection against the actual OpenSSH process tree.
static pid_t parentOf(pid_t process) {
    struct proc_bsdinfo info = {0};
    if (proc_pidinfo(process, PROC_PIDTBSDINFO, 0, &info, sizeof(info)) != sizeof(info)) return -1;
    return (pid_t)info.pbi_ppid;
}

bool towerPeer(int socket, pid_t ssh, const char *expected) {
    pid_t peer = -1;
    socklen_t length = sizeof(peer);
    if (getsockopt(socket, SOL_LOCAL, LOCAL_PEERPID, &peer, &length) || peer <= 1) return false;
    if (!expected) return peer == parentOf(getppid());
    char executable[PROC_PIDPATHINFO_MAXSIZE];
    return parentOf(peer) == ssh && proc_pidpath(peer, executable, sizeof(executable)) > 0
        && strcmp(expected, executable) == 0;
}

static NSAlert *towerAlert(const char *title, const char *message) {
    NSApplication *app = NSApplication.sharedApplication;
    NSAlert *alert = [[NSAlert alloc] init];
    alert.messageText = [NSString stringWithUTF8String:title];
    alert.informativeText = [NSString stringWithUTF8String:message];
    alert.window.level = NSModalPanelWindowLevel;
    [app activateIgnoringOtherApps:YES];
    return alert;
}

typedef bool (*ShouldClose)(const void *);

static NSModalResponse runPrompt(NSAlert *alert, ShouldClose expired, const void *context) {
    if (expired(context)) return NSModalResponseAbort;
    NSTimer *timer = [NSTimer timerWithTimeInterval:0.1 repeats:YES block:^(NSTimer *__unused timer) {
        if (NSApp.modalWindow == alert.window && expired(context)) [NSApp abortModal];
    }];
    [[NSRunLoop mainRunLoop] addTimer:timer forMode:NSModalPanelRunLoopMode];
    NSModalResponse result = [alert runModal];
    [timer invalidate];
    return result;
}

// Only called by a blocking SSH worker. AppKit owns the window on the main thread.
bool towerTrust(const char *host, const char *fingerprint, ShouldClose expired, const void *context) {
    __block bool trusted = false;
    dispatch_sync(dispatch_get_main_queue(), ^{
        NSAlert *alert = towerAlert(host, fingerprint);
        alert.alertStyle = NSAlertStyleWarning;
        [alert addButtonWithTitle:@"Cancel"];
        [alert addButtonWithTitle:@"Trust host"];
        trusted = runPrompt(alert, expired, context) == NSAlertSecondButtonReturn;
    });
    return trusted;
}

int towerSecret(const char *title, const char *message, bool allowRemember,
                char *buffer, size_t capacity, ShouldClose expired, const void *context) {
    __block int result = 0;
    dispatch_sync(dispatch_get_main_queue(), ^{
        NSAlert *alert = towerAlert(title, message);
        NSView *view = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, 340, allowRemember ? 68 : 32)];
        NSSecureTextField *value = [[NSSecureTextField alloc] initWithFrame:NSMakeRect(0, allowRemember ? 36 : 0, 340, 28)];
        value.accessibilityLabel = @"Authentication response";
        [view addSubview:value];
        NSButton *remember = [NSButton checkboxWithTitle:@"Remember on this Mac" target:nil action:nil];
        remember.state = NSControlStateValueOff;
        remember.frame = NSMakeRect(0, 0, 330, 24);
        if (allowRemember) [view addSubview:remember];
        alert.accessoryView = view;
        alert.window.initialFirstResponder = value;
        [alert addButtonWithTitle:@"Continue"];
        [alert addButtonWithTitle:@"Cancel"].keyEquivalent = @"\e";
        if (runPrompt(alert, expired, context) == NSAlertFirstButtonReturn) {
            result = -1;
            if ([value.stringValue getCString:buffer maxLength:capacity encoding:NSUTF8StringEncoding]) {
                result = (allowRemember && remember.state == NSControlStateValueOn) ? 2 : 1;
            }
        }
        value.stringValue = @"";
    });
    return result;
}

bool towerTouch(const char *host, ShouldClose expired, const void *context) {
    __block bool keepWaiting = true;
    dispatch_sync(dispatch_get_main_queue(), ^{
        NSAlert *alert = towerAlert(host, "Touch the security key to continue signing in.");
        [alert addButtonWithTitle:@"Cancel"];
        keepWaiting = runPrompt(alert, expired, context) != NSAlertFirstButtonReturn;
    });
    return keepWaiting;
}
