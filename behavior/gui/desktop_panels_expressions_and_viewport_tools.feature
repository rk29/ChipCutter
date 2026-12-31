@gui @widgets @modals @viewport @panels
Feature: Desktop expression editor, command palette, extended picking, panels, modals, and viewport tools
  As a CNC machinist
  I want expression inputs, the command palette, extended 3D viewport picking, the measure tool, stock caliper overlay, desktop modals, and inspector panels to respond to real widget interactions
  So that every interactive CAM authoring and inspection workflow operates predictably with zero layout drift

  Scenario Outline: Parameter expression input widget handles <interaction> with real keyboard events
    Given a desktop GUI project focused on an expression-enabled inspector field
    When I drive the expression input widget with <interaction>
    Then the expression input interaction <interaction> updates state with zero exotic glyphs

    Examples:
      | interaction               |
      | evaluate-unit-formula     |
      | autocomplete-popup-accept |
      | shift-and-ctrl-nudge      |
      | invalid-syntax-error      |
      | escape-cancel-edit        |

  Scenario Outline: Command palette executes real desktop action <action> from search input
    Given a desktop GUI project loaded with the Machined Plate sample
    When I open the command palette and execute <action>
    Then the command palette action <action> completes with zero exotic glyphs

    Examples:
      | action                 |
      | view-top-and-front     |
      | toggle-theme           |
      | open-tool-library      |
      | open-machine-manager   |
      | open-post-manager      |
      | open-settings          |

  Scenario Outline: Extended 3D viewport picking mode <mode> activates from inspector widgets and responds to clicks
    Given a desktop GUI project loaded with the Machined Plate sample
    When I drive extended 3D viewport pick workflow <mode>
    Then the extended 3D viewport pick workflow <mode> transitions state with zero exotic glyphs

    Examples:
      | mode                       |
      | op-planar-faces-pick       |
      | op-closed-loops-pick       |
      | op-open-chain-pick         |
      | op-holes-pick              |
      | op-bottom-height-pick      |
      | setup-wcs-xy-plane-pick    |
      | setup-lay-flat-face-pick   |
      | setup-align-edge-pick      |

  Scenario Outline: Viewport measure tool, reach heatmap, and stock caliper overlay respond to <workflow>
    Given a desktop GUI project loaded with the Machined Plate sample
    When I drive the viewport inspection overlay workflow <workflow>
    Then the viewport inspection overlay workflow <workflow> renders with zero exotic glyphs

    Examples:
      | workflow                     |
      | measure-two-targets-and-z    |
      | reach-heatmap-overlay        |
      | stock-caliper-probe-card     |
      | sketch-and-rotary-gizmos     |

  Scenario Outline: Desktop modal and workspace panel <panel> renders and handles real widget clicks
    Given a desktop GUI project loaded with the Machined Plate sample
    When I interact with desktop modal or workspace panel <panel>
    Then the desktop panel interaction <panel> completes with zero exotic glyphs

    Examples:
      | panel                        |
      | tool-library-and-caliper     |
      | machine-manager-clone-edit   |
      | settings-mcp-section         |
      | gcode-preview-panel          |
      | backplot-inspector-panel     |
      | keep-out-region-inspector    |
      | project-properties-modal     |
      | setup-fixtures-tab           |

  Scenario Outline: Embedded GUI MCP focus tool focuses <target> in the active desktop workspace
    Given a desktop GUI project loaded with the Machined Plate sample
    When I focus <target> through the embedded GUI focus tool
    Then the embedded GUI workspace focuses <target> with zero exotic glyphs

    Examples:
      | target        |
      | setup-item    |
      | op-item       |
      | tool-item     |
      | sketch-item   |
      | fixture-item  |
      | model-item    |
      | avoid-item    |
