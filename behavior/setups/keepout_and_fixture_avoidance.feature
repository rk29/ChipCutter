@setups @workholding @keepout
Feature: Automatic Rapid Fixture Avoidance and Keep-Out Region Enforcement
  As a CNC Machinist
  I want automatic rapid lifts over clamps, setup fixture trimming that ignores spoilboards beneath the stock, keep-out region exclusion across 2D, 3D, and rotary operations, and indexed rotary fixture orientation awareness
  So that workholding clamps and keep-out zones are protected automatically without blocking valid cuts

  Scenario: Automatic rapid fixture avoidance lifts rapid moves safely over intermediate clamps to prevent fixture collisions
    Given a through-hole-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a drilling operation with a twist-drill cutter
    And a bridge-toe-clamp-across-rapids fixture
    When I disable automatic rapid fixture avoidance for the setup
    And I generate toolpaths for the setup
    And I run setup stock simulation
    And I enable automatic rapid fixture avoidance for the setup
    And I generate toolpaths for the setup
    And I run setup stock simulation
    Then disabling automatic rapid fixture avoidance inserts zero rapid lifts and reports a fixture collision
    And enabling automatic rapid fixture avoidance lifts rapid moves over the clamp with zero fixture collisions

  Scenario: Enabling Avoid All Setup Fixtures trims 2.5D and 3D cutting moves around clamps while ignoring a spoilboard beneath the stock
    Given a circular-dome 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    And the operation uses avoid-all-setup-fixtures
    When I generate toolpaths for the setup
    And I run multi-setup stock simulation
    Then cutting passes remove expected material while ignoring the spoilboard beneath the stock
    And setup stock simulation reports zero fixture-collisions
    And setup stock simulation reports zero critical-crashes-or-gouges

  Scenario: A sketched keep-out region excludes blocked segments on a 2D contour operation while cutting unblocked areas
    Given a pure-2d setup with rectangular-box stock
    And a 2d-contour operation with a flat-endmill cutter
    And a sketched-partial-avoidance keep-out region
    When I generate toolpaths for the setup
    Then every operation excludes cutting moves inside its inflated keep-out region
    And every operation still cuts its remaining unblocked areas

  Scenario: A sketched keep-out region excludes blocked segments on a V-Carve operation while carving unblocked halves
    Given a pure-2d setup with rectangular-box stock
    And a v-carve operation with a v-bit cutter
    And a sketched-partial-avoidance keep-out region
    When I generate toolpaths for the setup
    Then every operation excludes cutting moves inside its inflated keep-out region
    And every operation still cuts its remaining unblocked areas

  Scenario: A sketched keep-out region over a hole causes drilling to skip the blocked hole with a warning while drilling unblocked holes
    Given a prismatic-bracket 3D model
    And a 3-axis setup with rectangular-box stock
    And a drilling operation with a twist-drill cutter
    And a sketched-partial-avoidance keep-out region
    When I generate toolpaths for the setup
    Then the drilling operation skips blocked holes with a warning
    And every operation still cuts its remaining unblocked areas

  Scenario: A sketched keep-out region excludes blocked segments on a 3D waterline surfacing operation while cutting unblocked regions
    Given a circular-dome 3D model
    And a 3-axis setup with rectangular-box stock
    And a 3d-waterline operation with a ball-nose cutter
    And a sketched-partial-avoidance keep-out region
    When I generate toolpaths for the setup
    Then every operation excludes cutting moves inside its inflated keep-out region
    And every operation still cuts its remaining unblocked areas

  Scenario: A sketched keep-out region excludes blocked segments on a 3D edge deburring operation while deburring unblocked edges
    Given a prismatic-bracket 3D model
    And a 3-axis setup with rectangular-box stock
    And a 3d-edge-deburring operation with a chamfer-mill cutter
    And a sketched-partial-avoidance keep-out region
    When I generate toolpaths for the setup
    Then every operation excludes cutting moves inside its inflated keep-out region
    And every operation still cuts its remaining unblocked areas

  Scenario: Excluding the entire cutting area with a keep-out region fails toolpath generation with a clear error
    Given a circular-dome 3D model
    And a 3-axis setup with rectangular-box stock
    And a 3d-scallop operation with a ball-nose cutter
    And a full-machining-area keep-out region
    When I attempt to generate toolpaths for the setup
    Then toolpath generation fails with an actionable error

  Scenario: A rotary axial keep-out zone splits rotary passes across the obstruction with safe radial retracts
    Given a lobed-rotary-shaft 3D model
    And a 4-axis-rotary setup with cylindrical stock
    And a rotary-2-linear operation with a ball-nose cutter
    And a rotary-4-axis-sim operation with a ball-nose cutter
    And a rotary-axial-center-band keep-out region
    When I generate toolpaths for the setup
    And I run 4th-axis-rotary stock simulation
    Then rotary passes machine both sides of the axial keep-out band with safe radial retracts across the obstruction
    And 4th-axis-rotary stock simulation reports zero collisions

  Scenario: Indexed rotary fixture avoidance excludes clamps on the active machined face and ignores clamps rotated underneath the workpiece
    Given a prismatic-block 3D model
    And a indexed-3-plus-1 setup with cylindrical stock
    And a top-side-indexed-clamp fixture
    And a facing operation with a flat-endmill cutter
    And the operation uses indexed-opposite-angle-fixture-avoidance
    When I generate toolpaths for the setup
    Then the active-face indexed pass excludes the top-side fixture
    And the opposite-face indexed pass machines across the center unobstructed
