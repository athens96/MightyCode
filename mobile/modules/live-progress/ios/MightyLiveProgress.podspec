Pod::Spec.new do |s|
  s.name           = 'MightyLiveProgress'
  s.version        = '1.0.0'
  s.summary        = 'Live Activity for a running task in Mighty Code'
  s.description    = 'Starts, updates and ends the Mighty Code Live Activity (lock screen and Dynamic Island)'
  s.author         = 'Mighty Code'
  s.homepage       = 'https://mightycode.dev'
  s.platforms      = { :ios => '16.4' }
  s.swift_version  = '5.9'
  s.source         = { git: '' }
  s.static_framework = true
  s.dependency 'ExpoModulesCore'
  s.frameworks     = 'ActivityKit', 'AppIntents', 'WidgetKit'
  s.source_files = '**/*.{h,m,mm,swift,hpp,cpp}'
end
