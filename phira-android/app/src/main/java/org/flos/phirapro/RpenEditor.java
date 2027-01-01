package org.flos.phirapro;

import android.app.Activity;
import android.content.Intent;
import android.graphics.Bitmap;
import android.graphics.Color;
import android.graphics.Rect;
import android.net.Uri;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import android.util.Log;
import android.view.Gravity;
import android.view.InputDevice;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.PixelCopy;
import android.view.View;
import android.view.ViewGroup;
import android.webkit.JavascriptInterface;
import android.webkit.ValueCallback;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceError;
import android.webkit.WebResourceRequest;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.Button;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.TextView;
import android.widget.Toast;
import java.util.concurrent.atomic.AtomicBoolean;

/** Editor-only overlay. Files are selected by the system picker. */
final class RpenEditor {
    private static final String TAG = "PhiraProRpen";
    /** 中和会把整层渲染成实心黑的 backdrop-filter。 */
    private static final String SAFE_CSS =
            "(()=>{try{if(document.getElementById('phira-pro-safe-css'))return;"
            + "const s=document.createElement('style');s.id='phira-pro-safe-css';"
            + "s.textContent='*,*::before,*::after{backdrop-filter:none!important;-webkit-backdrop-filter:none!important}';"
            + "document.documentElement.appendChild(s);}catch(e){}})()";

    private final RpenFilePicker picker;
    private final Activity activity;
    private final FrameLayout root;
    private final WebView web;
    private final String origin;
    private final String address;
    private final LinearLayout loading;
    private final TextView loadingText;
    private final Button retry;
    private final Button safe;
    private final TextView modeButton;
    private final Handler handler = new Handler(Looper.getMainLooper());
    private final AtomicBoolean bootExit = new AtomicBoolean();
    private boolean booting = true;
    private boolean destroyed;
    private boolean softwareMode;
    private boolean autoSwitched;
    private String bootStage = "";
    private final Runnable timeout = () -> failBoot("Chart editor timed out: " + bootStage);
    private final Runnable blankCheck = this::checkBlank;

    RpenEditor(Activity activity, String address, boolean softwareRendering) {
        this.activity=activity;
        picker=new RpenFilePicker(activity);
        this.address=address;
        Uri uri=Uri.parse(address);
        if (!"http".equals(uri.getScheme()) || !"127.0.0.1".equals(uri.getHost())) throw new IllegalArgumentException("Invalid editor address");
        origin="http://127.0.0.1:"+uri.getPort()+"/";
        root=new FrameLayout(activity);root.setBackgroundColor(Color.rgb(23,29,38));
        web=new WebView(activity) {
            @Override public boolean dispatchGenericMotionEvent(MotionEvent event) {
                // Some WebViews turn hardware wheels into page scrolls without
                // delivering a DOM wheel to the non-scrolling editor canvas.
                if (event.getActionMasked()!=MotionEvent.ACTION_SCROLL ||
                        !event.isFromSource(InputDevice.SOURCE_CLASS_POINTER) ||
                        getWidth()==0 || getHeight()==0 || destroyed) {
                    return super.dispatchGenericMotionEvent(event);
                }
                float dy=-100f*event.getAxisValue(MotionEvent.AXIS_VSCROLL);
                if (dy==0) return super.dispatchGenericMotionEvent(event);
                MotionEvent original=MotionEvent.obtain(event);
                int keys=KeyEvent.normalizeMetaState(event.getMetaState());
                String wheel="globalThis.rpenMods?.editor?.phiraTouch?.nativeWheel?.("+
                        event.getX()/getWidth()+","+event.getY()/getHeight()+","+dy+","+
                        ((keys & KeyEvent.META_CTRL_ON)!=0)+","+((keys & KeyEvent.META_SHIFT_ON)!=0)+","+
                        ((keys & KeyEvent.META_ALT_ON)!=0)+","+((keys & KeyEvent.META_META_ON)!=0)+")";
                evaluateJavascript(wheel, handled -> {
                    try {
                        if (!destroyed && !"true".equals(handled)) super.dispatchGenericMotionEvent(original);
                    } finally {
                        original.recycle();
                    }
                });
                return true;
            }
        };
        WebSettings settings=web.getSettings();settings.setJavaScriptEnabled(true);settings.setDomStorageEnabled(true);
        settings.setAllowFileAccess(false);settings.setAllowContentAccess(true);settings.setMediaPlaybackRequiresUserGesture(false);
        settings.setBuiltInZoomControls(false);settings.setDisplayZoomControls(false);settings.setSupportMultipleWindows(false);
        web.setBackgroundColor(Color.rgb(23,29,38));
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            root.setForceDarkAllowed(false);
            web.setForceDarkAllowed(false);
            // RPEN already provides its own theme. The app targets Android 12 or lower.
            settings.setForceDark(WebSettings.FORCE_DARK_OFF);
        }
        softwareMode=softwareRendering;
        if (softwareMode) web.setLayerType(View.LAYER_TYPE_SOFTWARE, null);
        web.setWebViewClient(new WebViewClient(){
            @Override public void onPageStarted(WebView view,String url,android.graphics.Bitmap icon){startBoot();}
            @Override public void onPageFinished(WebView view,String url){
                if(!url.startsWith(origin))return;
                // 每次导航后重新中和一次，SPA 切换也覆盖到。
                view.evaluateJavascript(SAFE_CSS,null);
                if(!booting||!url.equals(view.getUrl()))return;
                // Classic syntax: this can still run when the module entry cannot parse.
                view.evaluateJavascript("typeof structuredClone === 'function' && typeof CSSStyleSheet !== 'undefined' && typeof CSSStyleSheet.prototype.replaceSync === 'function'", supported -> {
                    if("false".equals(supported)&&url.equals(view.getUrl()))
                        failBoot("The Android WebView is too old. Update Android System WebView or Chrome and try again.");
                });
            }
            @Override public void onReceivedError(WebView view,WebResourceRequest request,WebResourceError error){if(request.isForMainFrame())failBoot("Couldn't connect to the local chart editor service (" + error.getErrorCode() + ")");}
            @Override public void onReceivedHttpError(WebView view,WebResourceRequest request,android.webkit.WebResourceResponse response){if(request.isForMainFrame())failBoot("Couldn't load the chart editor page (HTTP " + response.getStatusCode() + ")");}
            @Override public boolean shouldOverrideUrlLoading(WebView view,String url){return !url.startsWith(origin);}
            @Override public boolean shouldOverrideUrlLoading(WebView view,WebResourceRequest request){return !request.getUrl().toString().startsWith(origin);}
        });
        web.addJavascriptInterface(new Object(){
            @JavascriptInterface public void ready(){activity.runOnUiThread(()->{
                if(destroyed)return;booting=false;handler.removeCallbacks(timeout);loading.setVisibility(View.GONE);
                Log.i(TAG, "page ready, layerType=" + web.getLayerType());
                scheduleBlankCheck();
            });}
            @JavascriptInterface public void bootStage(String text){activity.runOnUiThread(()->{
                if(destroyed||!booting||text==null||text.length()>160)return;
                bootStage=text;loadingText.setText(text);
            });}
            @JavascriptInterface public void bootFailed(String text){activity.runOnUiThread(()->{
                if(text!=null&&text.length()<=160)failBoot(text);
            });}
            @JavascriptInterface public void closeBoot(){activity.runOnUiThread(()->requestBootExit());}
            @JavascriptInterface public boolean directoryPicker(){return true;}
        },"PhiraEditorShell");
        web.setWebChromeClient(new WebChromeClient(){
            @Override public boolean onShowFileChooser(WebView view,ValueCallback<Uri[]> callback,FileChooserParams params){
                return picker.show(callback,params);
            }
        });
        root.addView(web,new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,ViewGroup.LayoutParams.MATCH_PARENT));
        loading=new LinearLayout(activity);loading.setOrientation(LinearLayout.VERTICAL);loading.setGravity(Gravity.CENTER);loading.setPadding(24,16,24,16);loading.setBackgroundColor(Color.rgb(23,29,38));
        loadingText=new TextView(activity);loadingText.setTextColor(Color.WHITE);loadingText.setTextSize(16);loadingText.setGravity(Gravity.CENTER);loading.addView(loadingText);
        LinearLayout actions=new LinearLayout(activity);actions.setGravity(Gravity.CENTER);loading.addView(actions);
        Button back=new Button(activity);back.setAllCaps(false);back.setText("Back to Pro");back.setOnClickListener(v->requestBootExit());actions.addView(back);
        retry=new Button(activity);retry.setText("Reload");retry.setOnClickListener(v->load(false));actions.addView(retry);
        safe=new Button(activity);safe.setText("Retry in compatibility mode");safe.setOnClickListener(v->load(true));actions.addView(safe);
        root.addView(loading,new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,ViewGroup.LayoutParams.MATCH_PARENT));
        // 右上角的小开关：出黑屏时点一下立刻在硬件/软件渲染之间切换，不需要退出编辑器。
        modeButton=new TextView(activity);
        modeButton.setText(softwareMode?"SW":"HW");modeButton.setTextColor(Color.WHITE);modeButton.setTextSize(11);
        modeButton.setGravity(Gravity.CENTER);modeButton.setAlpha(0.35f);
        modeButton.setPadding(16,8,16,8);
        modeButton.setBackgroundColor(Color.rgb(0,0,0));
        modeButton.setOnClickListener(v->{autoSwitched=false;setSoftware(!softwareMode);});
        FrameLayout.LayoutParams modeLp=new FrameLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT,ViewGroup.LayoutParams.WRAP_CONTENT);
        modeLp.gravity=Gravity.TOP|Gravity.END;
        modeLp.topMargin=8;modeLp.rightMargin=8;
        root.addView(modeButton,modeLp);
        activity.addContentView(root,new ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,ViewGroup.LayoutParams.MATCH_PARENT));
        load(false);
    }

    /** 切换 WebView 的合成方式。同一个页面内即时生效，不丢编辑状态。 */
    private void setSoftware(boolean software){
        if(destroyed)return;
        softwareMode=software;
        web.setLayerType(software?View.LAYER_TYPE_SOFTWARE:View.LAYER_TYPE_NONE,null);
        web.invalidate();
        modeButton.setText(software?"SW":"HW");
        Log.i(TAG, "render mode -> " + (software?"software":"hardware"));
        String message=autoSwitched?"Detected a black screen in the editor; switched to software rendering":(software?"Editor switched to software rendering":"Editor switched to hardware rendering");
        Toast.makeText(activity,message,Toast.LENGTH_SHORT).show();
        if(!software)scheduleBlankCheck();
    }

    private void scheduleBlankCheck(){
        handler.removeCallbacks(blankCheck);
        handler.postDelayed(blankCheck,1800);
    }

    /**
     * 取窗口实际合成后的画面采样。亮度接近全黑而网页应当已经画出内容时，
     * 说明这一帧没上屏，自动切软件渲染兜底，并保留日志供反馈。
     */
    private void checkBlank(){
        if(destroyed||booting||softwareMode||!root.isShown()||!root.hasWindowFocus())return;
        if(Build.VERSION.SDK_INT<Build.VERSION_CODES.O)return;
        final android.view.Window window=activity.getWindow();
        if(window==null)return;
        View decor=window.getDecorView();
        final int width=decor.getWidth(),height=decor.getHeight();
        if(width<=0||height<=0)return;
        final Bitmap shot=Bitmap.createBitmap(48,27,Bitmap.Config.ARGB_8888);
        try{
            PixelCopy.request(window,new Rect(0,0,width,height),shot,result->{
                if(destroyed||booting||softwareMode||!root.isShown()||!root.hasWindowFocus())return;
                if(result!=PixelCopy.SUCCESS){Log.w(TAG,"frame sample failed: "+result);return;}
                int[] pixels=new int[48*27];
                shot.getPixels(pixels,0,48,0,0,48,27);
                long sum=0;int bright=0;
                for(int p:pixels){
                    int l=((p>>16&255)*3+(p>>8&255)*6+(p&255))/10;
                    sum+=l;if(l>40)bright++;
                }
                double avg=sum/(double)pixels.length;
                Log.i(TAG,"frame sample avg="+String.format("%.1f",avg)+" bright="+bright);
                if(avg<10&&bright<pixels.length/200&&!autoSwitched){
                    autoSwitched=true;
                    Log.w(TAG,"editor frame is black, falling back to software rendering");
                    setSoftware(true);
                }
            },handler);
        }catch(RuntimeException error){
            Log.w(TAG,"frame sample unavailable",error);
        }
    }

    private void load(boolean safeMode){
        web.stopLoading();
        startBoot();
        Uri.Builder url=Uri.parse(address).buildUpon();
        if(safeMode)url.appendQueryParameter("mods","off").appendQueryParameter("skin","default");
        web.loadUrl(url.build().toString());
    }
    private void startBoot(){if(destroyed)return;handler.removeCallbacks(blankCheck);booting=true;bootStage="Loading chart editor page";loading.setVisibility(View.VISIBLE);loadingText.setText(bootStage);retry.setVisibility(View.GONE);safe.setVisibility(View.GONE);handler.removeCallbacks(timeout);handler.postDelayed(timeout,50000);}
    private void failBoot(String message){if(destroyed||!booting)return;handler.removeCallbacks(timeout);loadingText.setText(message);retry.setVisibility(View.VISIBLE);safe.setVisibility(View.VISIBLE);}
    private void requestBootExit(){if(!destroyed&&booting)bootExit.set(true);}
    boolean takeBootExit(){return bootExit.getAndSet(false);}
    void visible(boolean visible){
        if(destroyed)return;
        root.setVisibility(visible?View.VISIBLE:View.GONE);
        // Macroquad polls editor exit and trial requests in the game's draw callback.
        if(visible){
            web.onResume();web.requestFocus();
            if(!booting)scheduleBlankCheck();
        }else{
            handler.removeCallbacks(blankCheck);
            web.evaluateJavascript("globalThis.rpenMods?.editor.pause()",null);
            web.onPause();
        }
    }
    boolean back(){if(root.getVisibility()!=View.VISIBLE)return false;if(booting)requestBootExit();else web.evaluateJavascript("globalThis.phiraEditor?.requestClose()",null);return true;}
    boolean result(int request,int code,Intent data){
        return picker.result(request,code,data);
    }
    void destroy(){
        destroyed=true;handler.removeCallbacks(timeout);handler.removeCallbacks(blankCheck);picker.destroy();
        web.stopLoading();web.removeJavascriptInterface("PhiraEditorShell");web.destroy();
        if(root.getParent()!=null)((ViewGroup)root.getParent()).removeView(root);
    }
}
