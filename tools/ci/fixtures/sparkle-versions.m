// Sparkle's own version order, from the pinned framework (test-sparkle-appcast.py):
// prints -1, 0 or 1 for each pair of arguments (older newer ...).
#import <Foundation/Foundation.h>

int main(int argc, const char *argv[]) {
    @autoreleasepool {
        NSBundle *framework = [NSBundle bundleWithPath:[NSString stringWithUTF8String:argv[1]]];
        if (![framework loadAndReturnError:NULL]) return 2;
        id comparator = [NSClassFromString(@"SUStandardVersionComparator") performSelector:@selector(defaultComparator)];
        if (!comparator) return 2;
        for (int i = 2; i + 1 < argc; i += 2) {
            NSComparisonResult order = ((NSComparisonResult (*)(id, SEL, NSString *, NSString *))[comparator methodForSelector:@selector(compareVersion:toVersion:)])(
                comparator, @selector(compareVersion:toVersion:), [NSString stringWithUTF8String:argv[i]], [NSString stringWithUTF8String:argv[i + 1]]);
            printf("%ld\n", (long)order);
        }
    }
    return 0;
}
