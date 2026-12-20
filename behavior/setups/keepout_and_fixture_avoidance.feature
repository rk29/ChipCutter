@setups @workholding @keepout
Feature: Automatic Rapid Fixture Avoidance and Keep-Out Region Enforcement
  As a CNC Machinist
  I want automatic rapid lifts over clamps, setup fixture trimming that ignores spoilboards beneath the stock, keep-out region exclusion across 2D, 3D, and rotary operations, and indexed rotary fixture orientation awareness
  So that workholding clamps and keep-out zones are protected automatically without blocking valid cuts

  Scenario: Disabling automatic rapid fixture avoidance inserts zero rapid lifts and collides with an intermediate clamp
    Given a through-hole-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a drilling operation with a twist-drill cutter
    And a bridge-toe-clamp-across-rapids fixture
    And automatic rapid fixture avoidance is disabled for the setup
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then disabling automatic rapid fixture avoidance inserts zero rapid lifts and reports a fixture collision

  Scenario: Enabling automatic rapid fixture avoidance lifts rapid moves over an intermediate clamp with zero fixture collisions
    Given a through-hole-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a drilling operation with a twist-drill cutter
    And a bridge-toe-clamp-across-rapids fixture
    And automatic rapid fixture avoidance is enabled for the setup
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then enabling automatic rapid fixture avoidance lifts rapid moves over the clamp with zero fixture collisions

  Scenario: Enabling Avoid All Setup Fixtures trims 2.5D cutting moves around an east clamp while ignoring a spoilboard beneath the stock
    Given a 2.5D block setup with an east toe clamp, an MDF spoilboard, and avoid-all-fixtures enabled
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then cutting passes remove at least 5000 mm3 of stock while ignoring the spoilboard beneath the stock
    And setup stock simulation reports zero fixture-collisions
    And setup stock simulation reports zero rapid-into-stock-crashes

  Scenario: Enabling Avoid All Setup Fixtures trims 3D adaptive and parallel passes around a pedestal clamp without gouging the dome
    Given a 3D circular-dome setup with a pedestal toe clamp and avoid-all-fixtures enabled
    When I generate toolpaths for the setup
    And I run volumetric-3d stock simulation
    Then cutting passes remove at least 20000 mm3 of stock while avoiding the pedestal clamp
    And volumetric stock simulation reports zero fixture-collisions
    And volumetric stock simulation reports zero critical-crashes-or-gouges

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

  Scenario: Excluding the entire cutting area with a keep-out region fails toolpath generation with an empty-toolpath error
    Given a circular-dome 3D model
    And a 3-axis setup with rectangular-box stock
    And a 3d-scallop operation with a ball-nose cutter
    And a full-machining-area keep-out region
    When I attempt to generate toolpaths for the setup
    Then toolpath generation fails with a keepout-excludes-all-geometry error

  Scenario Outline: A rotary axial keep-out zone splits rotary passes across the obstruction with safe radial retracts
    Given a lobed-rotary-shaft 3D model
    And a 4-axis-rotary setup with cylindrical stock
    And a <rotary_op> operation with a ball-nose cutter
    And a rotary-axial-center-band keep-out region
    When I generate toolpaths for the setup
    And I run 4th-axis-rotary stock simulation
    Then the <rotary_op> passes machine both sides of the axial keep-out band with safe radial retracts
    And 4th-axis-rotary stock simulation reports zero collisions

    Examples:
      | rotary_op        |
      | rotary-2-linear  |
      | rotary-4-axis-sim |

  Scenario: Indexed rotary fixture avoidance excludes clamps mounted on the active machined face
    Given a prismatic-block 3D model
    And a indexed-3-plus-1 setup with cylindrical stock
    And a top-side-indexed-clamp fixture
    And an indexed 3+1 facing operation at 0 degrees with avoid-all-fixtures enabled
    When I generate toolpaths for the setup
    Then the active-face indexed pass excludes the top-side fixture

  Scenario: Indexed rotary fixture avoidance ignores clamps rotated underneath the workpiece on the opposite face
    Given a prismatic-block 3D model
    And a indexed-3-plus-1 setup with cylindrical stock
    And a top-side-indexed-clamp fixture
    And an indexed 3+1 facing operation at 180 degrees with avoid-all-fixtures enabled
    When I generate toolpaths for the setup
    Then the opposite-face indexed pass machines across the center unobstructed
