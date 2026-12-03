package dev.nsh.securestorage;

import android.content.Context;
import android.content.DialogInterface;
import android.hardware.biometrics.BiometricPrompt;
import android.os.Build;
import android.os.CancellationSignal;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.Executor;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.function.Function;

public final class BiometricGate implements Function<Object, Object> {
    static final int OK = 0;
    static final int CANCELLED = 1;
    static final int FAILED = 2;
    static final int UNAVAILABLE = 3;
    static final int ERROR = 4;

    private static final long TIMEOUT_SECONDS = 120;
    private static final int DEVICE_CREDENTIAL = 0x8000;

    private static final class Outcome extends BiometricPrompt.AuthenticationCallback {
        private final AtomicBoolean done = new AtomicBoolean(false);
        private final AtomicInteger result = new AtomicInteger(ERROR);
        private final CountDownLatch latch = new CountDownLatch(1);

        void finish(int code) {
            if (done.compareAndSet(false, true)) {
                result.set(code);
                latch.countDown();
            }
        }

        @Override
        public void onAuthenticationSucceeded(BiometricPrompt.AuthenticationResult authentication) {
            finish(OK);
        }

        @Override
        public void onAuthenticationError(int errorCode, CharSequence message) {
            finish(classify(errorCode));
        }
    }

    static int classify(int errorCode) {
        switch (errorCode) {
            case 5:
            case 10:
            case 13:
            case 3:
                return CANCELLED;
            case 7:
            case 9:
                return FAILED;
            case 1:
            case 11:
            case 12:
            case 14:
                return UNAVAILABLE;
            default:
                return ERROR;
        }
    }

    @Override
    public Object apply(Object input) {
        try {
            Object[] args = (Object[]) input;
            return Integer.valueOf(
                    run(
                            (Context) args[0],
                            (String) args[1],
                            (String) args[2],
                            (String) args[3],
                            Integer.parseInt((String) args[4]),
                            Boolean.parseBoolean((String) args[5])));
        } catch (Throwable error) {
            return Integer.valueOf(ERROR);
        }
    }

    private static int run(
            Context context,
            String title,
            String subtitle,
            String negative,
            int authenticators,
            boolean confirmation)
            throws InterruptedException {
        final Outcome outcome = new Outcome();
        Executor executor = context.getMainExecutor();
        BiometricPrompt.Builder builder =
                new BiometricPrompt.Builder(context).setTitle(title).setSubtitle(subtitle);
        if (Build.VERSION.SDK_INT >= 29) {
            builder.setConfirmationRequired(confirmation);
        }
        boolean credential = (authenticators & DEVICE_CREDENTIAL) != 0;
        if (Build.VERSION.SDK_INT >= 30) {
            builder.setAllowedAuthenticators(authenticators);
        }
        if (!credential || Build.VERSION.SDK_INT < 30) {
            builder.setNegativeButton(
                    negative,
                    executor,
                    new DialogInterface.OnClickListener() {
                        @Override
                        public void onClick(DialogInterface dialog, int which) {
                            outcome.finish(CANCELLED);
                        }
                    });
        }
        CancellationSignal signal = new CancellationSignal();
        builder.build().authenticate(signal, executor, outcome);
        if (!outcome.latch.await(TIMEOUT_SECONDS, TimeUnit.SECONDS)) {
            signal.cancel();
            outcome.finish(CANCELLED);
        }
        return outcome.result.get();
    }
}
