@gui @panels @simulation
Feature: Application Settings, Machine Manager, G-Code Preview, and Simulation UI Controls
  As a CNC Machinist
  I want to configure preferences, customize CNC machine profiles, verify split-by-tool G-code safety gates, control simulation playback, and inspect shaded 3D heatmaps
  So that every machine setting, post-processor check, and visual simulation review behaves predictably before I cut metal

  Scenario Outline: Configuring the <group> Application Settings section updates desktop preferences
    Given an open desktop workspace
    When I configure the <group> section in Application Settings
    Then Application Settings stays within 1 px drift across 10 frames and applies the <group> preferences

    Examples:
      | group                  |
      | general-and-viewport   |
      | simulation-and-machine |
      | mcp-server             |

  Scenario: Cloning, editing, applying, and deleting a custom profile in Machine Manager restores machine count
    Given an open desktop workspace
    When I clone, edit, and apply a custom machine profile and then delete it in Machine Manager
    Then Machine Manager stays within 1 px drift across 10 frames, visits all 3 tabs, and restores the machine count

  Scenario: Inspecting split-by-tool G-code tabs, Post Inspector, post profile switch, and backplot viewer
    Given an open desktop workspace
    When I inspect split-by-tool G-code tabs, switch post profiles, and open the backplot G-code viewer
    Then G-Code Preview renders split files, opens the Post Inspector, switches to the new profile, and renders backplot lines with 0 exotic glyphs

  Scenario: Triggering G-Code Preview export safety gates enforces unverified and critical-crash confirmations
    Given an open desktop workspace
    When I trigger the unverified and critical-crash G-Code Preview export safety gates
    Then both G-Code Preview safety-gate modals stay within 1 px drift across 10 frames with 0 exotic glyphs

  Scenario: Driving Simulation panel transport controls and playback advances the timeline
    Given an open desktop workspace
    And the workspace contains generated toolpaths and completed stock simulation results
    When I drive Simulation panel transport buttons, arrow-key stepping, and Play and Pause controls
    Then Simulation transport reaches timeline end, steps forward and back, jumps to next op and tool, and advances time on Play

  Scenario: Toggling Simulation panel scrubbing modes, tolerance reset, and metrology cards updates panels
    Given an open desktop workspace
    And the workspace contains generated toolpaths and completed stock simulation results
    When I toggle Distance and Time scrubbing, reset verification tolerances, and inspect Simulation metrology cards
    Then Distance scrubbing toggles, tolerances reset to defaults, and metrology and multi-setup summary cards render with 0 exotic glyphs

  Scenario Outline: Switching the simulation stock display to <mode> renders the shaded heatmap and legend
    Given an open desktop workspace
    And the workspace contains generated toolpaths and completed stock simulation results
    When I switch the simulation stock display to <mode> and capture the 3D viewport
    Then the <mode> stock view renders a non-empty legend and non-blank shaded pixels distinct from the baseline

    Examples:
      | mode            |
      | error-deviation |
      | cutting-speed   |
      | surface-finish  |

  Scenario: Capturing extended 3D viewport snapshots renders daylight, fixture-plate, rotary, and gizmo overlays
    Given an open desktop workspace
    When I capture offscreen 3D viewport snapshots for daylight ghost-part, fixture-plate grid, and rotary and gizmo overlays
    Then every extended 3D viewport snapshot renders non-blank shaded pixels distinct from the baseline with pin and snap overlays
