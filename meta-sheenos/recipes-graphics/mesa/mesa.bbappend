# Only what the phone's GPU and a Wayland compositor need (FR-20): OpenGL ES
# through EGL and GBM on the Adreno driver. oe-core leaves that driver off, and
# would add a virtual GPU driver and video codecs. Mesa always adds softpipe, a
# software renderer; M2 check 3 makes sure that it isn't the one in use.
PACKAGECONFIG:class-target = "egl expat freedreno gallium gbm gles opengl wayland xmlconfig zlib"
