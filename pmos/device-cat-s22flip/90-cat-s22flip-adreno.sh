# Adreno 308 (a306a) Freedreno + GTK4 + WebKitGTK workarounds
# Credits: postmarketOS soc-qcom-msm89x7-adreno-a3xx-quirks & soc-qcom-msm89x7-gpu
export FD_MESA_DEBUG=inorder
export GSK_RENDERER=cairo
export WEBKIT_DISABLE_DMABUF_RENDERER=1
