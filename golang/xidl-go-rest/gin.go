package xidlgorest

import (
	"net/http"

	"github.com/gin-contrib/cors"
	"github.com/gin-gonic/gin"
)

func GinWriteJSONError(c *gin.Context, status int, code int, message string) {
	writeJSONError(c.Writer, status, code, message)
}

func GinDecodeBody(c *gin.Context, mime string, dst any) error {
	codec := MustCodecForMime(mime)
	return codec.Decode(c.Request.Body, dst)
}

func GinEncodeBody(c *gin.Context, mime string, value any) error {
	codec := MustCodecForMime(mime)
	c.Header("Content-Type", codec.ContentType())
	return codec.Encode(c.Writer, value)
}

func GinRequireAccept(c *gin.Context, mime string) error {
	return RequireAccept(c.Request, mime)
}

func GinRequireContentType(c *gin.Context, mime string) error {
	return RequireContentType(c.Request, mime)
}

func HandleMethodNotAllowed(c *gin.Context) {
	GinWriteJSONError(c, http.StatusMethodNotAllowed, http.StatusMethodNotAllowed, "method not allowed")
}

func GinPathString(c *gin.Context, key string) (string, error) {
	return ParseString(c.Param(key))
}

func GinCookieString(c *gin.Context, key string) (string, error) {
	return CookieString(c.Request, key)
}

func CORSMiddleware(origins []string) gin.HandlerFunc {
	config := cors.DefaultConfig()
	if len(origins) == 1 && origins[0] == "*" {
		config.AllowOriginFunc = func(origin string) bool {
			return true
		}
	} else if len(origins) > 0 {
		config.AllowOrigins = origins
	} else {
		config.AllowAllOrigins = true
	}
	config.AllowCredentials = true
	config.AllowMethods = []string{"GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"}
	config.AddAllowHeaders("Authorization", "Accept")
	return cors.New(config)
}
