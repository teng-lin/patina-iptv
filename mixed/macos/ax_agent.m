// Accessibility agent for rollback_check.py. dyld loads it into a locally built,
// ad hoc signed Patina process. It walks the tree AppKit gives assistive clients
// and performs their actions, one JSON request per line, on the main thread.
// It works while the screen is locked and needs no Accessibility permission.
#import <AppKit/AppKit.h>

static NSArray<NSString *> *labels(id node) {
    NSMutableArray *found = [NSMutableArray array];
    for (NSString *name in @[@"accessibilityLabel", @"accessibilityTitle", @"accessibilityValue",
                             @"accessibilityPlaceholderValue"]) {
        SEL selector = NSSelectorFromString(name);
        if (![node respondsToSelector:selector]) continue;
        id value = ((id (*)(id, SEL))[node methodForSelector:selector])(node, selector);
        if ([value isKindOfClass:NSAttributedString.class]) value = [value string];
        if ([value isKindOfClass:NSString.class] && [value length]) [found addObject:value];
    }
    return found;
}

static NSString *role(id node) {
    NSString *value = [node respondsToSelector:@selector(accessibilityRole)] ? [node accessibilityRole] : nil;
    return value ?: @"";
}

static BOOL allows(id node, SEL selector) {
    if (![node respondsToSelector:selector]) return NO;
    return ![node respondsToSelector:@selector(isAccessibilitySelectorAllowed:)]
        || [node isAccessibilitySelectorAllowed:selector];
}

static BOOL visit(id node, int depth, BOOL (^body)(id, int)) {
    if (depth > 100) return NO;
    if (body(node, depth)) return YES;
    if (![node respondsToSelector:@selector(accessibilityChildren)]) return NO;
    for (id child in [node accessibilityChildren])
        if (visit(child, depth + 1, body)) return YES;
    return NO;
}

static NSDictionary *perform(NSDictionary *request) {
    NSString *operation = request[@"op"], *label = request[@"label"], *wanted = request[@"role"];
    if ([operation isEqual:@"quit"]) {
        dispatch_async(dispatch_get_main_queue(), ^{ [NSApp terminate:nil]; });
        return @{@"found": @YES};
    }
    NSMutableArray *tree = [NSMutableArray array];
    __block id target = nil;
    BOOL press = [operation isEqual:@"press"], prefix = [request[@"prefix"] boolValue];
    for (NSWindow *window in NSApp.windows) {
        if (!window.isVisible) continue;
        visit(window, 0, ^BOOL(id node, int depth) {
            NSArray *names = labels(node);
            if ([operation isEqual:@"dump"]) {
                if (names.count) [tree addObject:@[@(depth), role(node), names]];
                return NO;
            }
            if (wanted.length && ![role(node) isEqual:wanted]) return NO;
            NSUInteger match = [names indexOfObjectPassingTest:^BOOL(NSString *name, NSUInteger i, BOOL *stop) {
                return prefix ? [name hasPrefix:label] : [name isEqual:label];
            }];
            if (match == NSNotFound) return NO;
            if (press && ([node respondsToSelector:@selector(isAccessibilityEnabled)] && ![node isAccessibilityEnabled]))
                return NO;
            if (press && !allows(node, @selector(accessibilityPerformPress))) return NO;
            target = node;
            return YES;
        });
        if (target) break;
    }
    if ([operation isEqual:@"dump"]) return @{@"found": @YES, @"tree": tree};
    if (!target) return @{@"found": @NO};
    if (press) return @{@"found": @YES, @"done": @([target accessibilityPerformPress])};
    if ([operation isEqual:@"type"]) {
        // AppKit exposes a text field through its cell.
        if ([target isKindOfClass:NSCell.class]) target = [target controlView];
        if (![target isKindOfClass:NSTextField.class])
            return @{@"found": @YES, @"done": @NO, @"why": NSStringFromClass([target class])};
        NSTextField *field = target;
        BOOL focused = [field.window makeFirstResponder:field] && field.currentEditor;
        if (focused) [(NSTextView *)field.currentEditor insertText:request[@"text"]
                                                 replacementRange:NSMakeRange(0, field.stringValue.length)];
        return @{@"found": @YES, @"done": @(focused && [field.stringValue isEqual:request[@"text"]]),
                 @"why": focused ? @"text differs" : @"no field editor"};
    }
    return @{@"found": @YES, @"done": @YES};
}

__attribute__((constructor)) static void start(void) {
    const char *descriptors = getenv("PATINA_CHECK_AGENT_FDS");
    int input, output;
    if (!descriptors || sscanf(descriptors, "%d,%d", &input, &output) != 2) return;
    unsetenv("PATINA_CHECK_AGENT_FDS");
    unsetenv("DYLD_INSERT_LIBRARIES");
    [NSThread detachNewThreadWithBlock:^{
        FILE *requests = fdopen(input, "r"), *replies = fdopen(output, "w");
        char *line = NULL;
        size_t capacity = 0;
        ssize_t length;
        while (requests && replies && (length = getline(&line, &capacity, requests)) > 0) @autoreleasepool {
            NSData *data = [NSData dataWithBytes:line length:(NSUInteger)length];
            NSDictionary *request = [NSJSONSerialization JSONObjectWithData:data options:0 error:nil];
            __block NSDictionary *reply = nil;
            dispatch_sync(dispatch_get_main_queue(), ^{ reply = perform(request); });
            NSData *encoded = [NSJSONSerialization dataWithJSONObject:reply options:0 error:nil];
            fwrite(encoded.bytes, 1, encoded.length, replies);
            fputc('\n', replies);
            fflush(replies);
        }
    }];
}
